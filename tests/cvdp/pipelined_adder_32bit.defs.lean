-- Reconstruct the mathematical result from the computed low bytes, carry
-- and the two unprocessed operand suffixes in each physical stage.
abbrev Word := BitVec 33
def source (s : State) : Packet Word :=
  ⟨n_start s, (n_A s).setWidth 33 + (n_B s).setWidth 33⟩
def data0 (s : State) : Word :=
  (n_add0_a3 s ++ n_add0_a2 s ++ n_add0_a1 s ++ n_add0_s0 s).setWidth 33 +
  ((n_add0_b3 s ++ n_add0_b2 s ++ n_add0_b1 s).setWidth 33 <<< 8) +
  ((BitVec.ofBool (n_add0_c0 s)).setWidth 33 <<< 8)
def data1 (s : State) : Word :=
  (n_add1_a3_d s ++ n_add1_a2_d s ++ n_add1_s1 s ++ n_add1_s0_d s).setWidth 33 +
  ((n_add1_b3_d s ++ n_add1_b2_d s).setWidth 33 <<< 16) +
  ((BitVec.ofBool (n_add1_c1 s)).setWidth 33 <<< 16)
def data2 (s : State) : Word :=
  (n_add2_a3_dd s ++ n_add2_s2 s ++ n_add2_s1_d s ++ n_add2_s0_dd s).setWidth 33 +
  ((n_add2_b3_dd s).setWidth 33 <<< 24) +
  ((BitVec.ofBool (n_add2_c2 s)).setWidth 33 <<< 24)
def data3 (s : State) := BitVec.ofBool (n_Co s) ++ n_S s
def datapath (s _t : State) := n_done s = n_add3_valid_r s
