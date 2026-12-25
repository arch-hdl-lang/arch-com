-- The read controller has three states in a two-bit register. In each of them
-- it reports not halted, so its clock stays enabled. The unused encoding 3 is
-- the only one that reports halted.
Gate.«n_mm2s_fsm.state_r» s ≠ 3
