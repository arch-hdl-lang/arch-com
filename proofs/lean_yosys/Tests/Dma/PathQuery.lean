import Lean

namespace Dma
def st := "|AxiDmaTop_s|"
def pin (name : String) := s!"(|AxiDmaTop_n {name}| s)"
def mux (b x y : String) := s!"(ite {b} {x} {y})"
def both (x y : String) := s!"(and {x} {y})"
def eq (x y : String) := s!"(= {x} {y})"
def imp (x y : String) := s!"(=> {x} {y})"
def all (xs : List String) := xs.foldr both "true"
def pair (w r : String) := mux "w" w r
def fifo (field : String) := pair (pin ("s2mm_fifo." ++ field)) (pin ("mm2s_fifo." ++ field))
def one (b : String) := mux b "#b00001" "#b00000"
def word (data last : String) := s!"(concat {mux last "#b1" "#b0"} {pin data})"
def wide (x : String) := s!"(bvadd #b000000001 ((_ zero_extend 1) {x}))"
def defn (n ty v : String) := s!"(define-fun {n} ((s {st}) (w Bool)) {ty} {v})\n"
def memory (j : Nat) :=
  let name := s!"mem[{j}]"
  pair s!"(concat #b0 {pin ("s2mm_fifo." ++ name)})" (pin ("mm2s_fifo." ++ name))

-- The same obligation covers both paths: w = false selects MM2S.
-- Bit 32 carries the read packet boundary. S2MM is length-programmed.
-- i is a universally quantified logical position, relative to rd_ptr.
def generate : IO Unit := do
  let rtl ← IO.FS.readFile "top.model"
  let fire := fun a b => both (pin a) (pin b)
  let m := pin "mm2s_fsm.state_r"
  let f := pin "s2mm_fsm.state_r"
  let count := pin "s2mm_fsm.beat_ctr_r"
  let len := pin "s2mm_fsm.num_beats_r"
  let issue := fire "m_axi_s2mm_aw_valid" "m_axi_s2mm_aw_ready"
  let send := eq f "#b011"
  let rst := pin "rst"
  let mut defs := defn "depth" "(_ BitVec 5)" s!"(bvsub {fifo "wr_ptr"} {fifo "rd_ptr"})"
  let addr := s!"((_ extract 3 0) (bvadd {fifo "rd_ptr"} i))"
  let lookup := (List.range 15).foldr (fun j acc =>
    mux (eq addr s!"(_ bv{j} 4)") (memory j) acc) (memory 15)
  defs := defs ++ s!"(define-fun slot ((s {st}) (w Bool) (i (_ BitVec 5))) (_ BitVec 33) {lookup})\n"
  for (name,value) in [
      ("putBeat",pair (fire "s_axis_s2mm_tvalid" "s_axis_s2mm_tready")
        (fire "m_axi_mm2s_r_valid" "m_axi_mm2s_r_ready")),
      ("outValid",pair (pin "m_axi_s2mm_w_valid") (pin "m_axis_mm2s_tvalid")),
      ("outReady",pair (pin "m_axi_s2mm_w_ready") (pin "m_axis_mm2s_tready")),
      ("getBeat",both "(outValid s w)" "(outReady s w)"),
      ("reading",eq m "#b10"), ("ar",fire "m_axi_mm2s_ar_valid" "m_axi_mm2s_ar_ready"),
      ("endR",both "(putBeat s w)" (pin "m_axi_mm2s_r_last")),
      ("bWait",eq f "#b100"), ("bFire",fire "m_axi_s2mm_b_valid" "m_axi_s2mm_b_ready"),
      ("aw",issue), ("sending",send),
      ("lastPin",pin "m_axi_s2mm_w_last"),
      ("wInv",imp s!"(or (= {f} #b001) (= {f} #b010))" (eq count "#x00"))] do
    defs := defs ++ defn name "Bool" value
  defs := defs ++ defn "incoming" "(_ BitVec 33)" (pair
    (word "s_axis_s2mm_tdata" "false") (word "m_axi_mm2s_r_data" (pin "m_axi_mm2s_r_last"))) ++
    defn "outgoing" "(_ BitVec 33)" (pair
    (word "m_axi_s2mm_w_data" "false") (word "m_axis_mm2s_tdata" (pin "m_axis_mm2s_tlast"))) ++
    defn "requested" "(_ BitVec 9)" (mux issue (wide (pin "m_axi_s2mm_aw_len")) "#b000000000") ++
    defn "leftW" "(_ BitVec 9)" (mux send (wide s!"(bvsub (bvsub {len} #x01) {count})") "#b000000000")
  -- All retained slots shift by one only on a successful dequeue.
  -- A simultaneous enqueue writes exactly the first free slot.
  let rest := s!"(bvsub (depth s w) {one "(getBeat s w)"})"
  let empty := "#b00000"
  let cap := "#b10000"
  let base := all [eq "(depth t w)" empty, "(not (reading t w))","(not (bWait t w))","(wInv t w)", "(not (sending t w))",eq "(leftW t w)" "#b000000000"]
  let rules := [
    s!"(bvule (depth t w) {cap})",
    imp "(getBeat s w)" s!"(distinct (depth s w) {empty})",
    eq "(depth t w)" s!"(bvadd {rest} {one "(putBeat s w)"})",
    imp "(outValid s w)" (all [s!"(distinct (depth s w) {empty})",
      eq "(outgoing s w)" "(slot s w #b00000)",
      eq (pair (pin "m_axi_s2mm_w_strb") (pin "m_axis_mm2s_tkeep")) "#xf"]),
    imp s!"(bvult i {rest})" (eq "(slot t w i)" s!"(slot s w (bvadd i {one "(getBeat s w)"}))"),
    imp "(putBeat s w)" (eq s!"(slot t w {rest})" "(incoming s w)"),
    imp "(and (outValid s w) (not (outReady s w)))" (all ["(outValid t w)",
      eq "(outgoing t w)" "(outgoing s w)", imp "w" (eq "(lastPin t w)" "(lastPin s w)")]),
    eq "(outValid s w)" s!"(and (distinct (depth s w) {empty}) (or (not w) (sending s w)))",
    eq (pair (pin "s_axis_s2mm_tready") (pin "m_axi_mm2s_r_ready"))
      s!"(and (distinct (depth s w) {cap}) (or w (= {m} #b10)))",
    imp "(not w)" (all [
      eq "(reading t w)" "(or (ar s w) (and (reading s w) (not (endR s w))))",
      imp "(ar s w)" "(not (reading s w))", imp "(endR s w)" "(reading s w)"]),
    imp "(and w (wInv s w))" (all [
      "(wInv t w)",
      "(bvule (leftW t w) (_ bv256 9))",
      "(bvule (requested s w) (_ bv256 9))",
      eq "(= (leftW s w) (_ bv0 9))" "(not (sending s w))",
      eq "(= (requested s w) (_ bv0 9))" "(not (aw s w))",
      eq "(bvadd (leftW s w) (requested s w))"
        "(bvadd (leftW t w) (ite (getBeat s w) #b000000001 #b000000000))",
      eq "(sending t w)" "(or (aw s w) (and (sending s w) (not (and (getBeat s w) (lastPin s w)))))",
      imp "(getBeat s w)" (eq "(lastPin s w)" "(= (leftW s w) #b000000001)"),
      imp "(aw s w)" "(not (sending s w))",
      eq "(bWait t w)" "(or (and (getBeat s w) (lastPin s w)) (and (bWait s w) (not (bFire s w))))",
      imp "(bFire s w)" "(bWait s w)",
      imp "(getBeat s w)" "(not (bWait s w))",
      imp (both (eq f "#b001") s!"(distinct (depth s w) {empty})") "(|AxiDmaTop_n m_axi_s2mm_aw_valid| t)"])]
  let next := fun (name : String) => s!"(|AxiDmaTop_n {name}| t)"
  -- Progress facts about the controller and FIFO pins. These check one
  -- transition. The temporal assumptions are confined to Delivery.lean.
  let progress := all [
    imp rst s!"(bvule {next "s2mm_fsm.state_r"} #b101)",
    imp s!"(not {rst})" (all [
      imp s!"(bvule {f} #b101)" s!"(bvule {next "s2mm_fsm.state_r"} #b101)",
      imp (eq f "#b000") (eq (next "s2mm_fsm.state_r") (mux (pin "s2mm_fsm_start_w") "#b001" "#b000")),
      imp (eq f "#b001") (all [
        s!"(or (= {next "s2mm_fsm.state_r"} #b001) (= {next "s2mm_fsm.state_r"} #b010))",
        imp "(distinct (depth s true) #b00000)" (eq (next "s2mm_fsm.state_r") "#b010")]),
      imp (eq f "#b010") (all [
        eq "(aw s true)" (pin "m_axi_s2mm_aw_ready"),
        eq (next "s2mm_fsm.state_r") (mux "(aw s true)" "#b011" "#b010")]),
      imp (eq f "#b100") (all [
        eq "(bFire s true)" (pin "m_axi_s2mm_b_valid"),
        eq (next "s2mm_fsm.state_r") (mux "(bFire s true)" "#b101" "#b100")]),
      imp (eq f "#b101") (eq (next "s2mm_fsm.state_r") "#b000"),
      eq (next "s2mm_done_w") "(bFire s true)",
      imp (both (eq m "#b00") (pin "mm2s_fsm_start_w")) (next "m_axi_mm2s_ar_valid"),
      imp (pin "m_axi_mm2s_ar_valid") (all [
        eq "(ar s false)" (pin "m_axi_mm2s_ar_ready"),
        imp "(not (ar s false))" (next "m_axi_mm2s_ar_valid")]),
      imp "(ar s false)" "(reading t false)",
      imp "(reading s false)" (all [
        "(not (ar s false))", eq "(reading t false)" "(not (endR s false))"]),
      eq (next "mm2s_done_w") "(endR s false)",
      imp "(and (sending s true) (not (getBeat s true)))" "(sending t true)",
      imp "(and (getBeat s true) (lastPin s true))" "(bWait t true)",
      imp "(= (depth s true) #b00000)" (eq "(putBeat s true)" (pin "s_axis_s2mm_tvalid")),
      imp "(and (reading s false) (= (depth s false) #b00000))"
        (eq "(putBeat s false)" (pin "m_axi_mm2s_r_valid")),
      imp "(and (sending s true) (distinct (depth s true) #b00000))" "(outValid s true)",
      imp "(distinct (depth s false) #b00000)" "(outValid s false)"])]
  let gate := all [progress,
    imp s!"(or {rst} (distinct {m} #b00) {pin "mm2s_fsm_start_w"} {pin "mm2s_sg_start_w"} {pin "mm2s_sg_active"})"
      (pin "mm2s_clk_en_w"),
    imp s!"(or {rst} (distinct {f} #b000) {pin "s2mm_fsm_start_w"} {pin "s2mm_sg_start_w"} {pin "s2mm_sg_active"})"
      (pin "s2mm_clk_en_w"),
    imp s!"(not {rst})" (all [
      imp (both (eq f "#b000") (pin "s2mm_fsm_start_w")) (all [
        eq (next "s2mm_fsm.state_r") "#b001",
        eq (next "s2mm_fsm.dst_addr_r") (pin "s2mm_fsm_addr_w"),
        eq (next "s2mm_fsm.num_beats_r") (pin "s2mm_fsm_beats_w")]),
      imp (eq f "#b001") (all [
        eq (next "s2mm_fsm.dst_addr_r") (pin "s2mm_fsm.dst_addr_r"),
        eq (next "s2mm_fsm.num_beats_r") len]),
      imp (eq f "#b010") (all [
        pin "m_axi_s2mm_aw_valid", eq (pin "m_axi_s2mm_aw_addr") (pin "s2mm_fsm.dst_addr_r"),
        eq (pin "m_axi_s2mm_aw_len") s!"(bvsub {len} #x01)",
        eq (pin "m_axi_s2mm_aw_size") "#b010", eq (pin "m_axi_s2mm_aw_burst") "#b01",
        imp s!"(not {pin "m_axi_s2mm_aw_ready"})" (all [
          next "m_axi_s2mm_aw_valid",eq (next "m_axi_s2mm_aw_addr") (pin "m_axi_s2mm_aw_addr"),
          eq (next "m_axi_s2mm_aw_len") (pin "m_axi_s2mm_aw_len")])]),
      eq (next "s2mm_done_w") "(bFire s w)"])]
  let goal := all [gate,imp rst base,imp s!"(and (not {rst}) (bvule (depth s w) {cap}))" (all rules)]
  let query := s!"(declare-const s {st})\n(declare-const t {st})\n(declare-const w Bool)\n(declare-const i (_ BitVec 5))\n(assert (|AxiDmaTop_t| s t))\n(assert (not {goal}))\n(check-sat)\n"
  IO.FS.writeFile "Path.smt2" (rtl ++ defs ++ query)
end Dma

def main := Dma.generate
