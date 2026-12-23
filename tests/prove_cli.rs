use std::process::{Command, Output};

fn arch() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.arg("prove");
    cmd
}

fn report(out: Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn rejects_unsupported_targets_before_starting_tools() {
    for (args, reason) in [
        (vec!["examples/nic400/Nic400ArCdcFifo.arch"], "single-clock"),
        (
            vec!["tests/axi_dma/S2mmFifo.arch", "--top", "Mm2sFifo"],
            "no matching FIFO",
        ),
        (
            vec!["tests/axi_dma/Mm2sFifo.arch", "--width", "0"],
            "UInt width",
        ),
    ] {
        let out = arch().args(args).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(log.contains(reason), "{log}");
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn fifo_rtl_proofs_and_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    for (source, name, width) in [
        ("tests/axi_dma/Mm2sFifo.arch", "Mm2sFifo", 33),
        ("tests/axi_dma/S2mmFifo.arch", "S2mmFifo", 32),
        ("examples/nic400/IncrHwdataFifo.arch", "IncrHwdataFifo", 32),
    ] {
        let mut cmd = arch();
        cmd.arg(source).arg("--out-dir").arg(tmp.path().join(name));
        if width == 33 {
            cmd.args(["--width", "33"]);
        }
        let out = cmd.output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} (depth 16, width {width})"))
                && log.contains("Fifo.eventual_delivery")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    // Keep the same proof and regenerate the transition relation with inverted writes.
    let dir = tmp.path().join("Mm2sFifo");
    let file = dir.join("fifo.sv");
    let rtl = std::fs::read_to_string(&file).unwrap();
    let mutant = rtl.replace("<= push_data;", "<= ~push_data;");
    assert_ne!(rtl, mutant);
    std::fs::write(file, mutant).unwrap();
    assert!(Command::new("yosys")
        .current_dir(&dir)
        .args(["-qs", "fifo.ys"])
        .status()
        .unwrap()
        .success());
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(dir.join("Fifo.lean"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let log = report(out);
    assert!(log.contains("The prover found a counterexample"), "{log}");
}
