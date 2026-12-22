import Lean

namespace WriteQuery

def top := "Nic400SlavePort"
def st := s!"|{top}_s|"
def pin (s n : String) := s!"(|{top}_n {n}| {s})"
def bit (s : String) (i : Nat) := s!"(= ((_ extract {i} {i}) {s}) #b1)"
def all (xs : List String) := xs.foldr (fun a b => s!"(and {a} {b})") "true"
def anyOf (xs : List String) := xs.foldr (fun a b => s!"(or {a} {b})") "false"
def phase (s : String) (i : Nat) := pin s s!"_threads._t{6+i}_state"
def dataAt (s : String) (i : Nat) := s!"(= {phase s i} #b01)"
def inv (s : String) := all ([0,1,2].map fun i =>
  let f := fun n => pin s ("_threads." ++ n)
  let held := f "_arb_inst_aw_lock.hold_valid_r"
  let owner := f "_arb_inst_aw_lock.hold_owner_r"
  let rel := f s!"_aw_lock_release_{6+i}"
  all [s!"(distinct {phase s i} #b11)", s!"(=> {rel} (= {phase s i} #b10))",
    s!"(=> {dataAt s i} (and {held} (= {owner} (_ bv{6+i} 4))))"])

-- The two-bit selector covers lanes 0, 1 and 2. Code 3 aliases lane 2.
def selectLane (f : Nat → String) :=
  s!"(ite (= i #b00) {f 0} (ite (= i #b01) {f 1} {f 2}))"
def lane (name : String) (w : Nat) := selectLane fun i =>
  let v := pin "s" ("ins_" ++ name)
  if w == 1 then bit v i else s!"((_ extract {w*i+w-1} {w*i}) {v})"
def defLane (name ty body : String) :=
  s!"(define-fun {name} ((s {st}) (i (_ BitVec 2))) {ty} {body})\n"
def flag (name : String) := lane name 1
def fire (ch : String) := s!"(and {flag (ch ++ "_valid")} {flag (ch ++ "_ready")})"
def bus (n : String) := pin "s" ("s_" ++ n)
def busFire (ch : String) := s!"(and {bus (ch ++ "_valid")} {bus (ch ++ "_ready")})"

def defs : String := Id.run do
  let mut d := s!"(define-fun invariant ((s {st})) Bool {inv "s"})\n"
  for (name,body) in [
    ("dataPhase", selectLane (dataAt "s")),
    ("respPhase", selectLane fun i => s!"(= {phase "s" i} #b10)"),
    ("aw", fire "aw"), ("w", fire "w"), ("b", fire "b"),
    ("lastW", flag "w_last"), ("validW", flag "w_valid"), ("readyW", bus "w_ready"),
    ("readyB", flag "b_ready"),
    ("offeredB", s!"(and {bus "b_valid"} (= ((_ extract 4 3) {bus "b_id"}) {selectLane fun i => s!"(_ bv{i} 2)"}))"),
    ("busAW", busFire "aw"), ("busW", busFire "w"), ("busB", busFire "b"),
    ("busLast", bus "w_last")] do
    d := d ++ defLane name "Bool" body
  for (name,field,width) in [("Addr","aw_addr",32),("ID","aw_id",5),("Len","aw_len",8),
      ("Data","w_data",32),("Strb","w_strb",4),("BID","b_id",5),("Resp","b_resp",2)] do
    let ty := s!"(_ BitVec {width})"
    d := d ++ defLane ("master" ++ name) ty (lane field width) ++ defLane ("slave" ++ name) ty (bus field)
  let attrs := all ([("aw_size",3),("aw_burst",2),("aw_cache",4),("aw_prot",3),
    ("aw_qos",4),("aw_region",4),("aw_lock",1)].map fun (field,w) =>
      s!"(= {lane field w} {bus field})")
  return d ++ defLane "sidebands" "Bool" attrs

def law := all [
  "(=> (aw s i) (and (not (dataPhase s i)) (not (respPhase s i))))",
  "(= (w s i) (and (dataPhase s i) (and (validW s i) (readyW s i))))",
  "(= (b s i) (and (respPhase s i) (and (offeredB s i) (readyB s i))))",
  "(= (dataPhase t i) (or (aw s i) (and (dataPhase s i) (not (and (w s i) (lastW s i))))))",
  "(= (respPhase t i) (or (and (w s i) (lastW s i)) (and (respPhase s i) (not (b s i)))))",
  "(=> (dataPhase s i) (not (busAW s i)))",
  "(=> (aw s i) (and (busAW s i) (and (= (masterAddr s i) (slaveAddr s i)) (and (= (masterID s i) (slaveID s i)) (= (masterLen s i) (slaveLen s i))))))",
  "(=> (w s i) (and (busW s i) (and (= (masterData s i) (slaveData s i)) (and (= (masterStrb s i) (slaveStrb s i)) (= (lastW s i) (busLast s i))))))",
  "(=> (b s i) (and (busB s i) (and (= (masterBID s i) (slaveBID s i)) (= (masterResp s i) (slaveResp s i)))))"]

def shared := all (["aw","w","b"].map fun ch =>
  let fireAt := fun i => s!"({ch} s (_ bv{i} 2))"
  let fires := [0,1,2].map fireAt
  all [s!"(= {busFire ch} {anyOf fires})",
    s!"(not (and {fireAt 0} (or {fireAt 1} {fireAt 2})))",
    s!"(not (and {fireAt 1} {fireAt 2}))"])

def generate : IO Unit := do
  let model ← IO.FS.readFile (top ++ ".model")
  let reset := s!"(and (not {pin "s" "rst"}) {pin "t" "rst"})"
  let active := s!"(and (and {pin "s" "rst"} {pin "t" "rst"}) (invariant s))"
  let base := "(and (invariant t) (and (not (dataPhase t i)) (not (respPhase t i))))"
  let prop := s!"(and (=> {reset} {base}) (=> {active} (and (invariant t) (and {law} (and (=> (aw s i) (sidebands s i)) {shared})))))"
  IO.FS.writeFile "WritePort.smt2" ("(set-logic QF_BV)\n" ++ model ++ defs ++
    s!"(declare-const s {st})\n(declare-const t {st})\n(declare-const i (_ BitVec 2))\n" ++
    s!"(assert (|{top}_t| s t))\n(assert (not {prop}))\n(check-sat)\n")
end WriteQuery

def main := WriteQuery.generate
