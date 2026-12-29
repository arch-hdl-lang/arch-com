-- A transaction carries PC, destination register and write-enable intent.
-- Register-file values arrive later, at Decode, and are checked separately.
abbrev Word := BitVec 38
def instruction (pc instr : BitVec 32) : Word :=
  pc ++ instr.extractLsb' 7 5 ++ BitVec.ofBool (instr.extractLsb' 0 7 != 0)
def source (s : State) : Packet Word :=
  ⟨true, instruction (n_branch_target s) (n_imem_data s)⟩
def data0 (s : State) := instruction (n_fetch_pc s) (n_fetch_instr s)
def data1 (s : State) := n_decode_pc s ++ n_decode_rd s ++ BitVec.ofBool (n_decode_opcode s != 0)
def data2 (s : State) := n_execute_pc s ++ n_execute_rd s ++ BitVec.ofBool (n_execute_we s)
def data3 (s : State) := n_pc_out s ++ n_wb_rd s ++ BitVec.ofBool (n_wb_we s)
def hazard (s : State) :=
  n_execute_we s && n_execute_rd s == (n_fetch_instr s).extractLsb' 7 5 && n_execute_rd s != 0
-- Decode stalls on a load-use hazard against Execute.
def stall1 (s : State) := hazard s
def result (s : State) :=
  let forward := n_execute_we s && n_execute_rd s == n_decode_rd s && n_execute_rd s != 0
  (bif forward then n_execute_alu_result s else n_decode_rs1_val s) + n_decode_rs2_val s
def datapath (s t : State) : Prop :=
  (n_decode_valid_r t = true →
    n_decode_rs1_val t = (bif hazard s then n_decode_rs1_val s else n_rs1_data s) ∧
    n_decode_rs2_val t = (bif hazard s then n_decode_rs2_val s else n_rs2_data s)) ∧
  (n_execute_valid_r t = true → n_execute_alu_result t = result s) ∧
  (n_writeback_valid_r t = true → n_wb_data t = n_execute_alu_result s) ∧
  (n_wb_we s = true → n_writeback_valid_r s = true)
