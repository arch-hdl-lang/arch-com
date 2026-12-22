import Lean

namespace FabricQuery
def st := "|Nic400Fabric_s|"
def pin (n : String) := s!"(|Nic400Fabric_n {n}| s)"
def bv (v w : Nat) := s!"(_ bv{v} {w})"
def eq (x y : String) := s!"(= {x} {y})"
def mux (c a b : String) := s!"(ite {c} {a} {b})"
def all (xs : List String) := xs.foldr (fun a b => s!"(and {a} {b})") "true"
def anyOf (xs : List String) := xs.foldr (fun a b => s!"(or {a} {b})") "false"
def imp (a b : String) := s!"(=> {a} {b})"
def sel (v : String) (w n : Nat) (f : Nat → String) :=
  (List.range n).foldr (fun i acc => mux (eq v (bv i w)) (f i) acc) (f n)
def mp (i : Nat) := s!"mp_{i}._threads."
def sp (j : Nat) := s!"sp_{j}._threads."
def cut (x : String) (i w : Nat) := s!"((_ extract {i*w+w-1} {i*w}) {x})"
def field (side name : String) (w : Nat) :=
  let v := pin (side ++ name)
  let data := if side == "s_" then sel "d" 3 3 (fun j => cut v j w)
    else sel "m" 2 2 (fun i => cut v i w)
  if w == 1 then eq data "#b1" else data
def master := field "m_"
def slave := field "s_"
def localPin := field "default_sl.m_"
def port (n : String) (w : Nat) :=
  if n == "r_id" || n == "b_id" then
    mux "(= d #b100)" s!"(concat m ((_ extract 2 0) {localPin n w}))" (slave n w)
  else mux "(= d #b100)" (localPin n w) (slave n w)
def owned (p name : String) (i : Nat) :=
  let arb := p ++ "_arb_inst_" ++ name ++ "."
  all [pin (arb ++ "hold_valid_r"), eq (pin (arb ++ "hold_owner_r")) (bv i 4),
    s!"(not {pin (p ++ "_" ++ name ++ "_release_" ++ toString i)})"]
def state (i j : Nat) := pin s!"{mp i}_t{9+j}_state"
def inv := all ((List.range 3).map fun i =>
  let defaultRead := pin s!"{mp i}_t4_state"
  let count := pin s!"default_sl._threads._t{2*i}_loop_cnt_0"
  let len := cut (pin "default_sl.rd_len") i 8
  let wr := pin s!"default_sl._threads._t{2*i+1}_state"
  let p := state i 4
  all [s!"(distinct {wr} #b11)",
       all ([0,1,2,3,5,6,7,8].map fun k => s!"(not {pin s!"{mp i}_t{k}_state"})"),
       all ((List.range 4).map fun j => all [s!"(not {pin s!"{sp j}_t{i}_state"})",s!"(not {pin s!"{sp j}_t{i+3}_state"})"]),
       eq defaultRead (pin s!"default_sl._threads._t{2*i}_state"),
       imp defaultRead s!"(bvule {count} ((_ zero_extend 8) {len}))",
       eq (eq p "#b01") (eq wr "#b01"),
       eq (eq p "#b10") (eq (cut (pin "default_sl.b_pending") i 1) "#b1"),
       imp (eq p "#b00") (eq wr "#b00"),
       all ((List.range 5).map fun j =>
         let a := state i j
         let link := if j == 4 then "true" else eq a (pin s!"{sp j}_t{6+i}_state")
         all [link, s!"(distinct {a} #b11)",
           imp (pin s!"{mp i}_aw_ch_release_{9+j}") (eq a "#b10"),
           imp (eq a "#b01") (owned (mp i) "aw_ch" (9+j)),
           if j == 4 then "true" else all [
             imp (pin s!"{sp j}_aw_lock_release_{6+i}") (eq a "#b10"),
             imp (eq a "#b01") (owned (sp j) "aw_lock" (6+i))]])])
def params := "(m (_ BitVec 2)) (id (_ BitVec 3)) (d (_ BitVec 3)) (wr Bool)"
def defn (name ty body : String) := s!"(define-fun {name} ((s {st}) {params}) {ty} {body})\n"
def arg (name : String) (x := "s") (d := "d") := s!"({name} {x} m id {d} wr)"
def flags : List (String × String) := Id.run do
  let via := fun (f : String → Nat → String) (a b : String) n w =>
    mux "wr" (f (a ++ n) w) (f (b ++ n) w)
  let ma := via master "aw_" "ar_"
  let sa := via port "aw_" "ar_"
  let mr := via master "b_" "r_"
  let sr := via port "b_" "r_"
  let fire := fun (f : String → Nat → String) => all [f "valid" 1, f "ready" 1]
  let ext := "(concat m id)"

  let phase := sel "m" 2 2 fun i => sel "d" 3 4 (state i)
  let busy := sel "m" 2 2 fun i => mux "wr" (pin s!"mp_{i}.wr_busy") (pin s!"mp_{i}.rd_busy")
  let addrEq := all ([("addr",32),("len",8),("size",3),("burst",2),("prot",3),
    ("cache",4),("qos",4),("region",4),("lock",1)].map fun (f,w) => eq (ma f w) (via slave "aw_" "ar_" f w))
  let defaultW := eq "d" "#b100"
  return [
    ("busy",s!"(distinct (bvand {busy} (bvshl #x01 ((_ zero_extend 5) id))) #x00)"),
    ("issue",all [fire ma, eq (ma "id" 3) "id"]),
    ("dispatch",all [fire sa, eq (sa "id" 5) ext]),
    ("addrOK",mux defaultW (mux "wr" "true" (eq (ma "len" 8) (localPin "ar_len" 8))) addrEq),
    ("received", all [fire mr, eq (mr "id" 3) "id"]),
    ("lastM",s!"(or wr {master "r_last" 1})"),
    ("offered", all [sr "valid" 1, eq (sr "id" 5) ext]),
    ("taken",all [arg "offered", sr "ready" 1]),
    ("ready",mr "ready" 1),
    ("lastS",s!"(or wr {port "r_last" 1})"),
    ("payloadOK",all [eq (mr "resp" 2) (sr "resp" 2),
      imp "(not wr)" (eq (master "r_data" 32) (port "r_data" 32)),
      imp defaultW (all [eq (sr "resp" 2) "#b11",imp "(not wr)" (eq (master "r_data" 32) "#x00000000")])]),
    ("contender", all [sr "valid" 1, eq s!"((_ extract 4 3) {sr "id" 5})" "m"]),
    ("dataPhase",eq phase "#b01"), ("bPhase",eq phase "#b10"),
    ("wBeat",fire (fun n w => master ("w_" ++ n) w)),
    ("wValid",master "w_valid" 1), ("wLast",master "w_last" 1),
    ("wReady",port "w_ready" 1),
    ("wSent", fire (fun n w => port ("w_" ++ n) w)),
    ("wOK",all [eq (master "w_last" 1) (port "w_last" 1),
      imp "(distinct d #b100)" (all [eq (master "w_data" 32) (slave "w_data" 32),
        eq (master "w_strb" 4) (slave "w_strb" 4)])]),
    ("startW",all [fire ma,eq "(dest s m id d wr)" "d"]),
    ("finishW",all [arg "wBeat", arg "wLast"]),
    ("doneB",all [fire sr,eq s!"((_ extract 4 3) {sr "id" 5})" "m"]),
    ("stored",eq s!"((_ extract 2 0) {field "default_sl." "wr_id" 5})" "id")]
def generate : IO Unit := do
  let model ← IO.FS.readFile "fabric.model"
  let addr := mux "wr" (master "aw_addr" 32) (master "ar_addr" 32)
  let dest := mux s!"(distinct ((_ extract 31 30) {addr}) #b00)" "#b100" s!"(concat #b0 ((_ extract 29 28) {addr}))"
  let rank := sel "m" 2 2 fun i =>
    s!"(bvsub ((_ zero_extend 8) {cut (pin "default_sl.rd_len") i 8}) {pin s!"default_sl._threads._t{2*i}_loop_cnt_0"})"
  let mut defs := s!"(define-fun invariant ((s {st})) Bool {inv})\n" ++
    defn "dest" "(_ BitVec 3)" dest ++ defn "remaining" "(_ BitVec 16)" rank
  for (n,f) in flags do defs := defs ++ defn n "Bool" f
  let someOf := fun n => anyOf ((List.range 5).map fun j => arg n "s" (bv j 3))
  let others := fun n => anyOf ((List.range 5).map fun j =>
    all [s!"(distinct d {bv j 3})",arg n "s" (bv j 3)])
  defs := defs ++ defn "competing" "Bool" (others "contender") ++
    defn "another" "Bool" (others "taken") ++ defn "retired" "Bool" (all [arg "received",arg "lastM"])
  let u := fun n => arg n "s" "d"
  let v := fun n => arg n "t" "d"
  let grant := (List.range 5).foldr (fun j acc => mux (arg "taken" "s" (bv j 3)) (bv j 3) acc) "#b111"
  defs := defs ++ defn "origin" "(_ BitVec 3)" grant
  let owners := (List.range 3).map fun k => s!"(dataPhase s {bv k 2} id d wr)"
  let shared := imp "(distinct d #b100)" (all [
    imp (u "wSent") (anyOf owners),
    imp (u "dataPhase") s!"(not (and {slave "aw_valid" 1} {slave "aw_ready" 1}))",
    imp (all [slave "aw_valid" 1,slave "aw_ready" 1]) s!"(bvult ((_ extract 4 3) {slave "aw_id" 5}) #b11)",
    s!"(not (and {owners[0]!} (or {owners[1]!} {owners[2]!})))",
    s!"(not (and {owners[1]!} {owners[2]!}))"])
  defs := defs ++ defn "localPending" "Bool" (mux "wr"
    (all [u "stored",s!"(or {u "dataPhase"} {u "bPhase"})"]) (u "offered"))
  let base := all [s!"(not {u "busy"})",s!"(not {v "busy"})",s!"(not {v "dataPhase"})",s!"(not {v "bPhase"})",imp "(= d #b100)" s!"(not {v "localPending"})"]
  let rules := [
    imp (u "busy") s!"(not {u "issue"})",
    eq (v "busy") s!"(or {u "issue"} (and {u "busy"} (not {u "retired"})))",
    eq (u "dispatch") s!"(and {u "issue"} (= {u "dest"} d))",
    imp (u "dispatch") (u "addrOK"),
    eq (u "received") (someOf "taken"),
    imp (u "taken") (all [u "received",eq (u "lastM") (u "lastS"),u "payloadOK",s!"(not {u "another"})"]),
    imp (u "taken") (eq (u "origin") "d"),
    imp (all [u "doneB",u "offered"]) (u "taken"),
    imp (all [u "offered",u "ready",s!"(not {u "competing"})",s!"(or (not wr) {u "bPhase"})"]) (u "taken"),
    imp "wr" (all [
      eq (v "dataPhase") s!"(or {u "startW"} (and {u "dataPhase"} (not {u "finishW"})))",
      eq (v "bPhase") s!"(or (and {u "dataPhase"} {u "finishW"}) (and {u "bPhase"} (not {u "doneB"})))",
      imp (u "dataPhase") (all [s!"(not {u "issue"})", eq (u "wBeat") s!"(and {u "wValid"} {u "wReady"})",
        eq (u "wSent") (u "wBeat"), imp (u "wBeat") (u "wOK")]),
      imp (u "wBeat") (someOf "dataPhase"),
      imp (u "taken") (u "bPhase"),
      imp (u "dispatch") (u "startW"),
      imp (u "dataPhase") s!"(not {u "startW"})",
      imp (u "bPhase") s!"(not {u "startW"})", shared]),
    imp "(distinct d #b100)" (imp (all [slave "ar_valid" 1,slave "ar_ready" 1]) s!"(bvult ((_ extract 4 3) {slave "ar_id" 5}) #b11)"),
    imp "(= d #b100)" (all [
      eq (v "localPending") s!"(or {u "dispatch"} (and {u "localPending"} (not (and {u "taken"} {u "lastS"}))))",
      imp (u "taken") (u "localPending"),
      imp (all ["(not wr)",u "dispatch"]) (v "offered"),
      imp (all ["wr",u "dispatch"]) (v "stored"),
      imp (all ["wr",u "dataPhase"]) (u "wReady"),
      imp (all ["wr",u "dataPhase",u "stored"]) (v "stored"),
      imp (all ["wr",u "bPhase",u "stored"]) (all [u "offered",
        imp (u "doneB") (u "taken"), imp s!"(not {u "doneB"})" (v "stored")]),
      imp (all [u "offered",s!"(not {u "taken"})"]) (all [v "offered",
        imp "(not wr)" (eq (v "remaining") (u "remaining"))]),
      imp (all ["(not wr)",u "taken",s!"(not {u "lastS"})"]) (all [v "offered",s!"(bvult {v "remaining"} {u "remaining"})"])])]
  let ok := "(and (bvult m #b11) (bvule d #b100))"
  let reset := "(and (not (|Nic400Fabric_n rst| s)) (|Nic400Fabric_n rst| t))"
  let live := "(and (and (|Nic400Fabric_n rst| s) (|Nic400Fabric_n rst| t)) (invariant s))"
  let prop := imp ok (all [imp reset s!"(and (invariant t) {base})",imp live s!"(and (invariant t) {all rules})"])
  let query := (defs ++ s!"(declare-const s {st})\n(declare-const t {st})\n" ++
    "(declare-const m (_ BitVec 2))\n(declare-const id (_ BitVec 3))\n(declare-const d (_ BitVec 3))\n(declare-const wr Bool)\n" ++
    s!"(assert (|Nic400Fabric_t| s t))\n(assert (not {prop}))\n(check-sat)\n")
  IO.FS.writeFile "Fabric.smt2" ("(set-logic QF_BV)\n" ++ model ++ query)
  -- Reachability sanity check, separate from the universal Lean obligations.
  let mut covers := "(set-logic QF_BV)\n" ++ model ++ defs
  for x in ["z","a","b","c"] do
    covers := covers ++ s!"(declare-const {x} {st})\n"
  covers := covers ++ "(assert (not (|Nic400Fabric_n rst| z)))\n" ++
    "(assert (and (|Nic400Fabric_n rst| a) (|Nic400Fabric_n rst| b) (|Nic400Fabric_n rst| c)))\n" ++
    "(assert (and (|Nic400Fabric_t| z a) (|Nic400Fabric_t| a b) (|Nic400Fabric_t| b c)))\n"
  for i in List.range 3 do
    for j in List.range 5 do
      for write in [false,true] do
        let event := fun n x => s!"({n} {x} {bv i 2} #b001 {bv j 3} {write})"
        let endAt := if write then "c" else "b"
        let path := all [event "issue" "a",event "dispatch" "a",
          if write then event "finishW" "b" else "true",
          event "taken" endAt,event "retired" endAt]
        covers := covers ++ s!"(push 1)\n(assert {path})\n(check-sat)\n(pop 1)\n"
  IO.FS.writeFile "FabricCover.smt2" covers
end FabricQuery
def main := FabricQuery.generate
