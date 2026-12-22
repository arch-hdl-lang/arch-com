import Lean

-- These queries use the unmodified flattened RTL. State s precedes t.
def cross := "Nic400Read2x2"
def slave := "Nic400DefaultSlave"
def fifo := "IncrHwdataFifo"
def wire (top x name : String) := s!"(|{top}_n {name}| {x})"
def step (top x y : String) := s!"(|{top}_t| {x} {y})"
def decl (top x : String) := s!"(declare-const {x} |{top}_s|)\n"
def eqv (a b : String) := s!"(= {a} {b})"
def neg (a : String) := s!"(not {a})"
def both (a b : String) := s!"(and {a} {b})"
def either (a b : String) := s!"(or {a} {b})"
def implies (a b : String) := s!"(=> {a} {b})"
def allOf (xs : List String) := xs.foldr both "true"
def slice (a : String) (hi lo : Nat) := s!"((_ extract {hi} {lo}) {a})"
def bit (a : String) (i : Nat) := eqv (slice a i i) "#b1"
def increment (a en : String) (w : Nat) :=
  s!"(ite {en} (bvadd {a} (_ bv1 {w})) {a})"
def active (top : String) := both (wire top "s" "rst") (wire top "t" "rst")
def invariant (top base nextBase inv nextInv env guarantee : String) :=
  allOf [
    implies (neg (wire top "s" "rst")) base,
    implies (allOf [neg (wire top "s" "rst"), wire top "t" "rst"]) (both nextBase nextInv),
    implies (allOf [active top, inv, env]) (both nextInv guarantee)]

def ar (x : String) := wire cross x
def request (x : String) (m j : Nat) :=
  both (ar x s!"m{m}_ar_valid") (eqv (slice (ar x s!"m{m}_ar_addr") 28 28) s!"#b{j}")
def pending (x : String) (m j : Nat) := ar x s!"_threads._t{2*m+j}_state"
def grant (x : String) (m j : Nat) := ar x s!"_threads._s{j}_ar_ch_grant_{2*m+j}"
def arFields := ["addr","id","len","size","burst"]
def stable (top port : String) (fields : List String) :=
  let s := wire top "s"
  let t := wire top "t"
  implies (both (s (port ++ "valid")) (neg (s (port ++ "ready"))))
    (both (t (port ++ "valid")) (allOf (fields.map fun f => eqv (s (port ++ f)) (t (port ++ f)))))
def pairs := [(0,0),(0,1),(1,0),(1,1)]
def freeID (x : String) (m : Nat) :=
  let id := ar x s!"m{m}_ar_id"
  let mask := s!"(bvshl #x01 ((_ zero_extend 5) {id}))"
  eqv s!"(bvand {ar x s!"busy{m}"} {mask})" "#x00"

def arInv (x : String) := allOf (pairs.map fun (m,j) =>
  implies (pending x m j) (allOf [request x m j, freeID x m,
    neg (ar x s!"_threads._s{j}_ar_ch_release_{2*m+j}")]))

def route (x : String) (m j : Nat) :=
  both (ar x s!"s{j}_r_valid") (eqv (slice (ar x s!"s{j}_r_id") 3 3) s!"#b{m}")
def held (x : String) (m j : Nat) := ar x s!"_threads._t{4+2*j+m}_state"
def returnInv (x : String) := allOf (pairs.map fun (m,j) =>
  implies (held x m j) (both (route x m j)
    (eqv (ar x s!"prefer1_m{m}") (toString (j == 1)))))

-- The same concrete transition as SameID, with a symbolic slave j.
-- Expose events separately so the trace proof can follow a stalled beat.
def deliveryDefs (st : String) : String := Id.run do
  let port := fun (side field : String) =>
    let v := if side == "m" then "m" else "j"
    s!"(ite {v} {ar "s" (side ++ "1_" ++ field)} {ar "s" (side ++ "0_" ++ field)})"
  let src := port "s"
  let dst := port "m"
  let args := "(m Bool) (j Bool) (id (_ BitVec 3))"
  let defn := fun name params ty body =>
    s!"(define-fun {name} ((s {st}) {params}) {ty} {body})\n"
  let master := fun field => eqv (slice (src field) 3 3) "(ite m #b1 #b0)"
  let incoming := fun ch => both (src (ch ++ "_valid")) (master (ch ++ "_id"))
  let matchesId := fun ch => eqv (slice (src (ch ++ "_id")) 2 0) "id"
  let preferred := eqv s!"(ite m {ar "s" "prefer1_m1"} {ar "s" "prefer1_m0"})" "j"
  let other := s!"(ite j (routes s m false) (routes s m true))"
  let offer := "(offer s m j id)"
  let take := "(taken s m j id)"
  let won := "(winner s m j)"
  let ready := "(readyM s m)"
  let delivered := "(received s m id)"
  let fields := [("Data","data","(_ BitVec 32)"), ("Resp","resp","(_ BitVec 2)"), ("Last","last","Bool")]
  let mut defs := defn "validR" "" "Bool" (returnInv "s") ++
    defn "stableR" s!"(t {st})" "Bool" (both (stable cross "s0_r_" ["id","data","resp","last"])
      (stable cross "s1_r_" ["id","data","resp","last"])) ++
    defn "routes" "(m Bool) (j Bool)" "Bool" (incoming "r") ++
    defn "offer" args "Bool" (both "(routes s m j)" (matchesId "r")) ++
    defn "taken" args "Bool" (both offer (src "r_ready")) ++
    defn "readyM" "(m Bool)" "Bool" (dst "r_ready") ++
    defn "winner" "(m Bool) (j Bool)" "Bool" (both "(routes s m j)" (either (neg other) preferred)) ++
    defn "received" "(m Bool) (id (_ BitVec 3))" "Bool"
      (both (both (dst "r_valid") ready) (eqv (dst "r_id") "id")) ++
    defn "masterAddr" "(m Bool)" "(_ BitVec 32)" (dst "ar_addr") ++
    defn "slaveAddr" "(j Bool)" "(_ BitVec 32)" (src "ar_addr") ++
    defn "destination" "(m Bool)" "Bool" (bit (dst "ar_addr") 28) ++
    defn "dispatch" args "Bool" (both (both (incoming "ar") (src "ar_ready")) (matchesId "ar"))
  for (label,field,ty) in fields do
    defs := defs ++ defn ("src" ++ label) "(j Bool)" ty (src ("r_" ++ field)) ++
      defn ("out" ++ label) "(m Bool)" ty (dst ("r_" ++ field))
  let same := fun side x v => allOf (fields.map fun (label,_,_) =>
    eqv s!"({side}{label} {x} {v})" s!"(src{label} s j)")
  let hold := implies (both offer (neg take)) (both "(offer t m j id)"
    (both (same "src" "t" "j") (implies (either ready won) "(winner t m j)")))
  let forward := implies take (both delivered (same "out" "s" "m"))
  let law := allOf [
    eqv "(dispatch s m j id)" (both "(issue s m id)" (eqv "(destination s m)" "j")),
    implies "(dispatch s m j id)" (eqv "(slaveAddr s j)" "(masterAddr s m)"),
    eqv take (both offer (both won ready)), hold, forward,
    eqv delivered (either take "(taken s m (not j) id)"),
    neg (both take "(taken s m (not j) id)"),
    eqv "(retire s m id)" (both delivered "(outLast s m)")]
  let start := implies (both (neg (ar "s" "rst")) (ar "t" "rst")) "(validR t)"
  let guard := both (active cross) (both "(validR s)" (both "(stableR s t)"
    (both "(validAR s)" "(stableAR s t)")))
  return defs ++ defn "delivery" s!"(t {st}) {args}" "Bool"
    (both start (implies guard (both "(validR t)" law)))

-- Symbolic master and ID quantify over both masters and all eight IDs.
-- Include the address invariant's base and preservation in this query so
-- the trace theorem need never assume it at an arbitrary cycle.
def runSameID : IO Unit := do
  let model ← IO.FS.readFile (cross ++ ".model")
  let st := s!"|{cross}_s|"
  let select := fun field => s!"(ite m {ar "s" ("m1_" ++ field)} {ar "s" ("m0_" ++ field)})"
  let fire := fun ch => allOf [select (ch ++ "_valid"), select (ch ++ "_ready"),
    eqv (select (ch ++ "_id")) "id"]
  let mask := "(bvshl #x01 ((_ zero_extend 5) id))"
  let busy := neg (eqv s!"(bvand (ite m {ar "s" "busy1"} {ar "s" "busy0"}) {mask})" "#x00")
  let env := both (stable cross "m0_ar_" arFields) (stable cross "m1_ar_" arFields)
  let pred := fun name body =>
    s!"(define-fun {name} ((s {st}) (m Bool) (id (_ BitVec 3))) Bool {body})\n"
  let defs := s!"(define-fun validAR ((s {st})) Bool {arInv "s"})\n" ++
    s!"(define-fun stableAR ((s {st}) (t {st})) Bool {env})\n" ++
    pred "occupied" busy ++ pred "issue" (fire "ar") ++
    pred "retire" (both (fire "r") (select "r_last"))
  let b := "(occupied s m id)"
  let n := "(occupied t m id)"
  let i := "(issue s m id)"
  let r := "(retire s m id)"
  let base := implies (both (neg (ar "s" "rst")) (ar "t" "rst")) (both "(validAR t)" (neg n))
  let guard := both (active cross) (both "(validAR s)" "(stableAR s t)")
  let advance := both "(validAR t)" (both (implies b (neg i)) (eqv n (either i (both b (neg r)))))
  let prop := both (both base (implies guard advance)) "(delivery s t m j id)"
  IO.FS.writeFile "SameID.smt2" ("(set-logic QF_BV)\n" ++ model ++ defs ++ deliveryDefs st ++ decl cross "s" ++
    decl cross "t" ++ "(declare-const j Bool)\n(declare-const m Bool)\n(declare-const id (_ BitVec 3))\n" ++
    s!"(assert {step cross "s" "t"})\n(assert (not {prop}))\n(check-sat)\n")

def address : String := Id.run do
  let s := ar "s"
  let mut checks := []
  for j in [0,1] do
    let out := s!"s{j}_ar_"
    let g := s s!"_threads._s{j}_ar_ch_grant_packed"
    let req := s s!"_threads._s{j}_ar_ch_req_packed"
    -- One-hot-or-zero over all eight physical requester bits, and work conservation.
    checks := [s!"(= (bvand {g} (bvsub {g} #x01)) #x00)", s!"(= (bvand {g} {req}) {g})",
      eqv (s (out ++ "valid")) (either (pending "s" 0 j) (pending "s" 1 j)),
      eqv (s (out ++ "valid")) (either (grant "s" 0 j) (grant "s" 1 j)),
      stable cross out arFields] ++ checks
  for m in [0,1] do
    let src := s!"m{m}_ar_"
    let accepted := both (s (src ++ "valid")) (s (src ++ "ready"))
    for j in [0,1] do
      let dst := s!"s{j}_ar_"
      let g := grant "s" m j
      let sent := both g (s (dst ++ "ready"))
      -- A request persists until exactly its selected slave accepts it.
      checks := [eqv sent (both accepted (request "s" m j)),
        eqv (pending "t" m j) (allOf [request "s" m j, freeID "s" m, neg sent]),
        implies g (allOf (pending "s" m j :: arFields.map fun f =>
          let data := s (src ++ f)
          eqv (s (dst ++ f)) (if f == "id" then s!"(concat #b{m} {data})" else data)))] ++ checks
  let env := allOf ([0,1].map fun m => stable cross s!"m{m}_ar_" arFields)
  return invariant cross (allOf (pairs.map fun (m,j) => neg (pending "s" m j)))
    (allOf (pairs.map fun (m,j) => neg (pending "t" m j))) (arInv "s") (arInv "t") env (allOf checks)

def runQuery (name top prop : String) : IO Unit := do
  let model ← IO.FS.readFile (top ++ ".model")
  let script := "(set-logic QF_BV)\n" ++ model ++ decl top "s" ++ decl top "t" ++
    s!"(assert {step top "s" "t"})\n(assert (not {prop}))\n(check-sat)\n"
  IO.FS.writeFile (name ++ ".smt2") script

-- Packed master lane i occupies bits [w*i+w-1 : w*i].
def lane (i : Nat) (x name : String) (w : Nat) :=
  slice (wire slave x name) (i*w+w-1) (i*w)
def flag (i : Nat) (x name : String) := bit (wire slave x ("m_" ++ name)) i
def count (i : Nat) (x : String) := wire slave x s!"_threads._t{2*i}_loop_cnt_0"
def length16 (i : Nat) (x : String) := s!"((_ zero_extend 8) {lane i x "rd_len" 8})"
def phase (i : Nat) (x : String) := wire slave x s!"_threads._t{2*i+1}_state"

def readInv (i : Nat) (x : String) :=
  implies (flag i x "r_valid") s!"(bvule {count i x} {length16 i x})"

def reads (i : Nat) :=
  let s := flag i "s"
  let t := flag i "t"
  let a := lane i "s"
  let b := lane i "t"
  let accept := both (s "ar_valid") (s "ar_ready")
  let finish := both (s "r_ready") (s "r_last")
  let keep := both (s "r_valid") (neg finish)
  let payload := [("m_r_id",5),("m_r_resp",2),("m_r_data",32),("m_r_last",1)]
  invariant slave (neg (s "r_valid")) (neg (t "r_valid")) (readInv i "s") (readInv i "t") "true" (allOf [
    eqv (s "ar_ready") (neg (s "r_valid")),
    eqv (t "r_valid") (either accept keep),
    implies accept (allOf [eqv (count i "t") "#x0000",
      eqv (b "rd_id" 5) (a "m_ar_id" 5), eqv (b "rd_len" 8) (a "m_ar_len" 8)]),
    implies keep (allOf [eqv (b "rd_id" 5) (a "rd_id" 5), eqv (b "rd_len" 8) (a "rd_len" 8),
      eqv (count i "t") (increment (count i "s") (s "r_ready") 16)]),
    implies (s "r_valid") (allOf [eqv (a "m_r_id" 5) (a "rd_id" 5),
      eqv (a "m_r_resp" 2) "#b11", eqv (a "m_r_data" 32) "#x00000000",
      eqv (s "r_last") (eqv (count i "s") (length16 i "s"))]),
    implies (both (s "r_valid") (neg (s "r_ready")))
      (both (t "r_valid") (allOf (payload.map fun (n,w) => eqv (a n w) (b n w))))])

-- The thread may overlap states, but the registered response slot
-- separates a final W handshake from its B, even if READY changes.
def bslot (i : Nat) (x : String) := bit (wire slave x "b_pending") i
def writeInv (i : Nat) (x : String) := allOf [
  neg (eqv (phase i x) "#b11"),
  implies (eqv (phase i x) "#b10") (bslot i x),
  implies (eqv (phase i x) "#b01") (neg (bslot i x))]

def writes (i : Nat) :=
  let s := flag i "s"
  let t := flag i "t"
  let a := lane i "s"
  let b := lane i "t"
  let idle := eqv (phase i "s") "#b00"
  let data := eqv (phase i "s") "#b01"
  let aw := both (s "aw_valid") (s "aw_ready")
  let last := allOf [s "w_valid", s "w_ready", s "w_last"]
  let stall := both (s "b_valid") (neg (s "b_ready"))
  let empty := fun x => both (eqv (phase i x) "#b00") (neg (flag i x "b_valid"))
  invariant slave (empty "s") (empty "t") (writeInv i "s") (writeInv i "t")
    "true" (allOf [
      eqv (s "aw_ready") (both (neg data) (neg stall)),
      eqv (s "w_ready") (either data (both idle aw)),
      eqv (s "b_valid") (bslot i "s"),
      eqv (t "b_valid") (either stall last),
      implies data (neg (s "b_valid")),
      implies last (both (t "b_valid") (eqv (b "m_b_id" 5) (b "wr_id" 5))),
      eqv (eqv (phase i "t") "#b01") (both (either aw data) (neg last)),
      eqv (b "wr_id" 5) s!"(ite {aw} {a "m_aw_id" 5} {a "wr_id" 5})",
      implies (s "b_valid") (both (eqv (a "m_b_id" 5) (a "wr_id" 5)) (eqv (a "m_b_resp" 2) "#b11")),
      implies stall (allOf [t "b_valid", eqv (a "m_b_id" 5) (b "m_b_id" 5),
        eqv (a "m_b_resp" 2) (b "m_b_resp" 2)])])

-- Exercise the former failures with real handshakes from reset. The
-- universal checks above and below do not assume these particular traces.
inductive Scenario where
  | collision | stalled | reuse
  deriving BEq

def twoReads (mode : Scenario) : String := Id.run do
  let same := mode == .reuse
  let stall := mode == .stalled
  let secondIssue := if same then 7 else 4
  let firstBeat := if stall then 6 else 5
  let secondBeat := if same then 8 else firstBeat + 1
  let mut terms := []
  for i in [:9] do
    let f := ar s!"x{i}"
    let second := i >= 3 && i <= secondIssue
    terms := [neg (f "m1_ar_valid"), eqv (f "m0_ar_valid") (toString (i > 0 && i <= secondIssue)),
      eqv (f "m0_ar_id") (if second && !same then "#b010" else "#b001"),
      eqv (f "m0_ar_addr") (if second then "#x10000000" else "#x00000000"),
      eqv (f "m0_ar_len") "#x00", eqv (f "m0_ar_size") "#b010", eqv (f "m0_ar_burst") "#b01",
      eqv (f "m0_ar_ready") (toString (i == 2 || i == secondIssue)),
      eqv (f "m0_r_ready") (toString (!(stall && i == 5))),
      f "s0_ar_ready", f "s1_ar_ready"] ++ terms
    for j in [0,1] do
      let p := s!"s{j}_"
      let id := if j == 0 || same then "#x1" else "#x2"
      let data := if j == 0 then "#x00000001" else "#x00000002"
      let issue := i == (if j == 0 then 2 else secondIssue)
      let start := if j == 0 then 5 else if same then 8 else if stall then 6 else 5
      let stop := if j == 0 then firstBeat else secondBeat
      let returning := i >= start && i <= stop
      terms := [eqv (f (p ++ "ar_valid")) (toString issue),
        eqv (f (p ++ "r_valid")) (toString returning),
        eqv (f (p ++ "r_id")) id, eqv (f (p ++ "r_data")) data,
        eqv (f (p ++ "r_resp")) "#b00", f (p ++ "r_last")] ++ terms
      if issue then terms := eqv (f (p ++ "ar_id")) id :: terms
      if returning then terms := eqv (f (p ++ "r_ready")) (toString (i == stop)) :: terms
    let first := i >= 5 && i <= firstBeat
    terms := eqv (f "m0_r_valid") (toString (first || i == secondBeat)) :: terms
    if first || i == secondBeat then
      terms := [f "m0_r_last", eqv (f "m0_r_id") (if first || same then "#b001" else "#b010"),
        eqv (f "m0_r_data") (if first then "#x00000001" else "#x00000002")] ++ terms
  return allOf terms

-- Both slaves may respond to the same master. Only the chosen source
-- transfers. The other stays valid and gets priority on the next beat.
def responses : String := Id.run do
  let f := ar "s"
  let fields := ["id","data","resp","last"]
  let env := both (stable cross "s0_r_" fields) (stable cross "s1_r_" fields)
  let mut checks := []
  for m in [0,1] do
    let out := s!"m{m}_r_"
    let wins := fun x j => both (route x m j) (either (neg (route x m (1-j)))
      (eqv (ar x s!"prefer1_m{m}") (toString (j == 1))))
    let take := fun j => both (route "s" m j) (f s!"s{j}_r_ready")
    checks := [stable cross out fields, neg (both (take 0) (take 1)),
      eqv (either (take 0) (take 1)) (both (f (out ++ "valid")) (f (out ++ "ready"))),
      eqv (f (out ++ "valid")) (either (route "s" m 0) (route "s" m 1))] ++ checks
    for j in [0,1] do
      let src := s!"s{j}_r_"
      let ready := f (out ++ "ready")
      checks := [eqv (take j) (both (wins "s" j) ready),
        implies (both (wins "s" j) (neg ready)) (wins "t" j),
        implies (allOf [route "s" m j, neg (wins "s" j), ready]) (wins "t" j),
        implies (wins "s" j) (allOf (fields.map fun field =>
          let v := f (src ++ field)
          eqv (f (out ++ field)) (if field == "id" then slice v 2 0 else v)))] ++ checks
  return invariant cross (allOf (pairs.map fun (m,j) => neg (held "s" m j)))
    (allOf (pairs.map fun (m,j) => neg (held "t" m j))) (returnInv "s") (returnInv "t") env (allOf checks)

def occupancy (x : String) :=
  s!"(bvsub {wire fifo x "wr_ptr"} {wire fifo x "rd_ptr"})"
def bounded (x : String) := s!"(bvule {occupancy x} #b10000)"

-- Circular FIFO refinement. All sixteen words are checked independently,
-- including on simultaneous pop/push and pointer wrap.
def queue : String := Id.run do
  let s := wire fifo "s"
  let t := wire fifo "t"
  let push := both (s "push_valid") (s "push_ready")
  let pop := both (s "pop_valid") (s "pop_ready")
  let mut checks := [
    eqv (s "push_ready") (neg (eqv (occupancy "s") "#b10000")),
    eqv (s "pop_valid") (neg (eqv (occupancy "s") "#b00000")),
    eqv (t "wr_ptr") (increment (s "wr_ptr") push 5),
    eqv (t "rd_ptr") (increment (s "rd_ptr") pop 5),
    eqv (occupancy "t") s!"(bvsub {increment (occupancy "s") push 5} (ite {pop} #b00001 #b00000))",
    stable fifo "pop_" ["data"]]
  for i in [:16] do
    let slot := s!"mem[{i}]"
    let atPtr := fun name => eqv (slice (s name) 3 0) s!"(_ bv{i} 4)"
    let write := both push (atPtr "wr_ptr")
    checks := eqv (t slot) s!"(ite {write} {s "push_data"} {s slot})" ::
      implies (both (s "pop_valid") (atPtr "rd_ptr")) (eqv (s "pop_data") (s slot)) :: checks
  return invariant fifo (eqv (occupancy "s") "#b00000") (eqv (occupancy "t") "#b00000") (bounded "s") (bounded "t")
    "true" (allOf checks)

-- With two contenders and READY sustained, a pending request can lose
-- once, then must win. This is conditional progress, not fairness of READY.
def progress : String := Id.run do
  let mut props := []
  for (m,j) in pairs do
    let ready := s!"s{j}_ar_ready"
    let loser := allOf [pending "s" m j, neg (grant "s" m j), ar "s" ready]
    props := implies loser (both (pending "t" m j) (grant "t" m j)) :: props
  let env := allOf ([0,1].map fun m => stable cross s!"m{m}_ar_" arFields)
  return implies (allOf [active cross, arInv "s", env]) (allOf props)

-- Give every physical slot its logical rank relative to the head. An old
-- entry survives with its rank decremented exactly on a pop, or retires at
-- rank zero. Only a new push may create an entry, at the new tail.
def order : String := Id.run do
  let s := wire fifo "s"
  let push := both (s "push_valid") (s "push_ready")
  let pop := both (s "pop_valid") (s "pop_ready")
  let mut checks := []
  for i in [:16] do
    let rank := fun x => s!"((_ zero_extend 1) (bvsub (_ bv{i} 4) {slice (wire fifo x "rd_ptr") 3 0}))"
    let live := fun x => s!"(bvult {rank x} {occupancy x})"
    let head := eqv (rank "s") "#b00000"
    let keep := both (live "s") (neg (both head pop))
    let add := both push (eqv (slice (s "wr_ptr") 3 0) s!"(_ bv{i} 4)")
    let word := fun x => wire fifo x s!"mem[{i}]"
    checks := [eqv (live "t") (either keep add), neg (both keep add),
      implies keep (both (eqv (word "t") (word "s"))
        (eqv (rank "t") s!"(bvsub {rank "s"} (ite {pop} #b00001 #b00000))")),
      implies add (both (eqv (word "t") (s "push_data"))
        (eqv (rank "t") s!"(bvsub {occupancy "t"} #b00001)"))] ++ checks
  return implies (both (active fifo) (bounded "s")) (allOf checks)

-- Use Z3 only to propose a witness. Substitute the returned bit-vectors as
-- constants and prove the entire trace (including reset, transitions and
-- observed outputs) in Lean. There are no antecedents left to assume.
def witness (name top : String) (last : Nat) (goal : String) : IO Unit := do
  let model ← IO.FS.readFile (top ++ ".model")
  let header := "(set-logic QF_BV)\n" ++ model
  let names := (List.range (last+1)).map fun i => s!"x{i}"
  let mut terms := [goal]
  for i in [:last+1] do
    let rst := wire top s!"x{i}" "rst"
    terms := (if i == 0 then neg rst else rst) :: terms
    if i > 0 then terms := step top s!"x{i-1}" s!"x{i}" :: terms
  let prop := allOf terms
  let query := header ++ String.join (names.map (decl top)) ++
    s!"(assert {prop})\n(check-sat)\n(get-value ({String.intercalate " " names}))\n"
  let r ← IO.Process.output {cmd := "z3", args := #["-in","-T:30"]} (some query)
  let tokens := ((r.stdout.replace "(" " ").replace ")" " ").splitToList
    (fun c => c.isWhitespace) |>.filter (· != "")
  unless r.exitCode == 0 && tokens.head? == some "sat" && tokens.length == 1+2*names.length do
    throw (IO.userError s!"{name}: expected SAT witness, got {r.stdout} {r.stderr}")
  let mut defs := header
  for x in names, i in [:names.length] do
    let v := tokens[2*i+2]!
    let binary := v.startsWith "#b" && (v.drop 2).toString.toList.all fun c => c == '0' || c == '1'
    let hex := v.startsWith "#x" && (v.drop 2).toString.toList.all fun c =>
      c.isDigit || ('a' ≤ c && c ≤ 'f')
    unless tokens[2*i+1]! == x && (binary || hex) do
      throw (IO.userError s!"{name}: expected state literal for {x}")
    defs := defs ++ s!"(define-fun {x} () |{top}_s| {v})\n"
  IO.FS.writeFile (name ++ ".smt2") (defs ++ s!"(assert (not {prop}))\n(check-sat)\n")

-- Both masters target slave 0, stall, then drain in consecutive cycles.
def contention := allOf (
  [neg (ar "x2" "s0_ar_ready"), ar "x2" "s0_ar_valid",
    ar "x3" "s0_ar_ready", ar "x4" "s0_ar_ready",
    ar "x3" "m0_ar_ready", ar "x4" "m1_ar_ready"] ++
  ([1,2,3,4].flatMap fun i => [0,1].flatMap fun m =>
    let p := s!"m{m}_ar_"
    let x := s!"x{i}"
    eqv (ar x (p ++ "valid")) (toString (i < 4 || m == 1)) ::
    eqv (ar x (p ++ "addr")) "#x00000000" ::
    arFields.map fun f => eqv (ar x (p ++ f)) (ar "x1" (p ++ f))))

-- A two-beat response is stalled on its first beat, then completes.
def burst := allOf [
  flag 0 "x1" "ar_valid", flag 0 "x1" "ar_ready", eqv (lane 0 "x1" "m_ar_len" 8) "#x01",
  flag 0 "x2" "r_valid", neg (flag 0 "x2" "r_ready"), neg (flag 0 "x2" "r_last"),
  flag 0 "x3" "r_ready", flag 0 "x3" "r_valid", neg (flag 0 "x3" "r_last"),
  flag 0 "x4" "r_ready", flag 0 "x4" "r_valid", flag 0 "x4" "r_last"]

-- BREADY is high on WLAST but drops on the next edge.
def delayedB := allOf [
  flag 0 "x1" "aw_ready", flag 0 "x1" "aw_valid", neg (flag 0 "x1" "w_valid"),
  eqv (lane 0 "x1" "m_aw_len" 8) "#x00", neg (flag 0 "x1" "b_valid"),
  flag 0 "x2" "w_valid", flag 0 "x2" "w_ready", flag 0 "x2" "w_last",
  neg (flag 0 "x2" "b_valid"), flag 0 "x2" "b_ready",
  flag 0 "x3" "b_valid", neg (flag 0 "x3" "b_ready"),
  flag 0 "x4" "b_valid", flag 0 "x4" "b_ready",
  eqv (lane 0 "x4" "m_b_id" 5) (lane 0 "x1" "m_aw_id" 5)]

-- Queue two words, then push and pop together through the physical wrap.
def wrap : String := Id.run do
  let mut checks := []
  for i in [1:19] do
    let f := wire fifo s!"x{i}"
    checks := [f "push_valid", f "push_ready", eqv (f "push_data") s!"(_ bv{i} 32)",
      eqv (f "pop_ready") (toString (decide (i > 2)))] ++ checks
    if i > 2 then
      checks := f "pop_valid" :: eqv (f "pop_data") s!"(_ bv{i-2} 32)" :: checks
  return allOf checks

-- Two masters target one slave. Lane 1 waits behind lane 0's stalled
-- two-beat burst. The slave then returns lane 1's B first, under a stall.
def writeTrace : String := Id.run do
  let mut checks := []
  for k in [1,2,3,4,5,6,7,8,9] do
    let f := wire "Nic400SlavePort" s!"x{k}"
    let aw := if k == 1 then "#b001" else if k ≤ 5 then "#b010" else "#b000"
    let w := if k == 2 || k == 3 || k == 4 then "#b001" else if k == 6 then "#b010" else "#b000"
    let v := fun (p : Bool) => toString p
    checks := [
      eqv (f "ins_aw_valid") aw, eqv (f "ins_aw_id") "#b000000100000001",
      eqv (f "ins_aw_len") "#x000001", eqv (f "ins_aw_addr") "#x000000000000002000000000",
      f "s_aw_ready", eqv (f "s_aw_valid") (v (k == 1 || k == 5)),
      eqv (f "ins_w_valid") w, eqv (f "ins_w_last") (if k == 4 || k == 6 then "#b011" else "#b000"),
      eqv (f "ins_w_data") (if k == 4 then "#x00000000000000bb000000cc" else "#x00000000000000bb000000aa"),
      eqv (f "ins_w_strb") "#xfff", eqv (f "s_w_ready") (v (k != 2)),
      eqv (f "s_w_valid") (v (k == 2 || k == 3 || k == 4 || k == 6)),
      eqv (f "s_b_valid") (v (k ≥ 7)), eqv (f "s_b_id") (if k == 9 then "#b00001" else "#b01000"),
      eqv (f "s_b_resp") "#b10", eqv (f "ins_b_ready") (if k == 7 then "#b101" else "#b111"),
      eqv (f "ins_b_valid") (if k == 9 then "#b001" else if k ≥ 7 then "#b010" else "#b000"),
      eqv (f "s_b_ready") (v (k ≥ 8))] ++ checks
    if k == 2 || k == 3 || k == 4 || k == 6 then
      checks := eqv (f "s_w_data") (if k == 6 then "#x000000bb" else if k == 4 then "#x000000cc" else "#x000000aa") :: checks
  return allOf checks

def main (args : List String) : IO Unit := do
  runSameID
  if args == ["--same-id-only"] then return
  witness "WriteOverlap" "Nic400SlavePort" 9 writeTrace
  runQuery "Address" cross address
  runQuery "Progress" cross progress
  runQuery "Responses" cross responses
  runQuery "Reads" slave (allOf ([0,1,2].map reads))
  runQuery "Writes" slave (allOf ([0,1,2].map writes))
  runQuery "Queue" fifo queue
  runQuery "Order" fifo order
  witness "Collision" cross 8 (twoReads .collision)
  witness "Stalled" cross 8 (twoReads .stalled)
  witness "Reuse" cross 8 (twoReads .reuse)
  witness "Contention" cross 4 contention
  witness "Wrap" fifo 18 wrap
  witness "Burst" slave 4 burst
  witness "DelayedB" slave 4 delayedB
