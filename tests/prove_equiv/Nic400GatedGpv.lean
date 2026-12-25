-- While the controller is Gated (state Gated, encoded as 1) the register block holds no
-- response, so with its requests isolated nothing in it can change.
Gate.«n_ctrl.state_r» s = true →
  (Gate.«n_gpv.r_pending» s = false ∧ Gate.«n_gpv.b_pending» s = false)
