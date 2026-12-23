//! Contracts for one-cycle arbiters. The policy comes from the
//! declaration. The reference calculation never calls the selection hook.
use super::literal;
use arch::ast::{ArbiterDecl, ArbiterPolicy, Direction, ExprKind, ResetLevel, TypeExpr};
use miette::{bail, Result};

pub(super) struct ArbiterProof {
    pub lean: String,
    pub summary: String,
}

// Yosys exports one-bit nets as Bool and wider nets as BitVec.
fn lane(signal: &str, n: u32) -> String {
    if n == 2 {
        format!("bif {signal} s then 1 else 0")
    } else {
        format!("({signal} s : BitVec {}).setWidth 8", (n - 1).ilog2() + 1)
    }
}

pub(super) fn prepare(a: &ArbiterDecl) -> Result<ArbiterProof> {
    if a.latency != 1 {
        bail!("arbiter proofs require latency 1");
    }
    let [req] = a.port_arrays.as_slice() else {
        bail!("expected one valid/ready request array");
    };
    let port = &req.name.name;
    if !port.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || req.signals.len() != 2 + usize::from(a.lock_hold)
        || ![("valid", Direction::In), ("ready", Direction::Out)]
            .iter()
            .all(|(name, dir)| {
                req.signals.iter().any(|p| {
                    p.name.name == *name && p.direction == *dir && matches!(p.ty, TypeExpr::Bool)
                })
            })
    {
        bail!("expected an array of valid inputs and ready outputs");
    }
    let n = match &req.count_expr.kind {
        ExprKind::Ident(id) => a
            .params
            .iter()
            .find(|p| p.name.name == *id)
            .and_then(|p| p.default.as_ref())
            .and_then(literal),
        _ => literal(&req.count_expr),
    }
    .filter(|n| (2..=64).contains(n))
    .ok_or_else(|| {
        miette::miette!(
            "expected 2..=64 requesters with literal count or literal parameter default"
        )
    })?;
    let input = |name: &str| {
        a.ports
            .iter()
            .find(|p| p.name.name == name && p.direction == Direction::In)
            .map(|p| &p.ty)
    };
    let Some(TypeExpr::Reset(_, level)) = input("rst") else {
        bail!("expected rst input")
    };
    if !matches!(input("clk"), Some(TypeExpr::Clock(_)))
        || !["grant_valid", "grant_requester"].iter().all(|name| {
            a.ports
                .iter()
                .any(|p| p.name.name == *name && p.direction == Direction::Out)
        })
    {
        bail!("expected clk input and grant_valid, grant_requester outputs");
    }
    let nic400 = !a.lock_hold
        && n == 4
        && matches!(input("qos_packed"), Some(TypeExpr::UInt(w)) if literal(w)==Some(16));
    let (policy, label, rotates) = match &a.policy {
        ArbiterPolicy::Priority => (
            "def cursorOK (_ : State) := True
def cursor (_ : State) : Lane := 0
def eligible := requested",
            "fixed priority (lowest index first)",
            false,
        ),
        ArbiterPolicy::RoundRobin => (
            "def cursor (s : State) : Lane := @POINTER@
def cursorOK (s : State) := (cursor s).ult count = true
def eligible := requested",
            "round-robin priority",
            true,
        ),
        ArbiterPolicy::Custom(id) if id.name == "nic400_qos_pick" && nic400 => (
            include_str!("../../proofs/lean_yosys/Prove/Nic400Qos.lean.in"),
            "highest QoS with round-robin ties",
            true,
        ),
        _ => bail!(
            "supported arbiter policies are priority, round_robin and four-lane nic400_qos_pick"
        ),
    };
    let lock = if a.lock_hold {
        include_str!("../../proofs/lean_yosys/Prove/Lock.lean.in")
            .replace("@OWNER@", &lane("n_hold_owner_r", n))
            .replace(
                "@OWNER_CURSOR@",
                if rotates {
                    "cursor s = successor (owner s)"
                } else {
                    "True"
                },
            )
    } else {
        "def legal := cursorOK\ndef fresh (_ : State) := True".to_owned()
    };
    let mut fairness = String::new();
    if rotates {
        fairness.push_str(include_str!(
            "../../proofs/lean_yosys/Prove/RoundRobin.lean.in"
        ));
        if !a.lock_hold {
            fairness.push_str(include_str!(
                "../../proofs/lean_yosys/Prove/CycleBound.lean.in"
            ));
        }
    }
    let lean = include_str!("../../proofs/lean_yosys/Prove/Arbiter.lean.in")
        .replace("@POLICY@", policy)
        .replace("@POINTER@", &lane("n_rr_ptr_r", n))
        .replace("@LOCK@", &lock)
        .replace("@FAIRNESS@", &fairness)
        .replace(
            "@RESET@",
            if matches!(level, ResetLevel::Low) {
                "!n_rst s"
            } else {
                "n_rst s"
            },
        )
        .replace("@N@", &n.to_string())
        .replace("@PORT@", port)
        .replace("@WINNER@", &lane("n_grant_requester", n));
    let mut summary = format!("grant exclusivity, request matching, {label}");
    if a.lock_hold {
        summary.push_str(", owner retention until release or withdrawal");
    }
    if rotates {
        let unit = if a.lock_hold {
            "new arbitration opportunities"
        } else {
            "cycles"
        };
        summary.push_str(&format!(
            ", grant within {n} {unit} of continuous eligibility"
        ));
    }
    Ok(ArbiterProof { lean, summary })
}
