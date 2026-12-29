-- A scatter-gather engine leaves Idle (state 0) only with its channel marked
-- active, which keeps that channel's clock enabled until the engine returns.
(Gate.«n_mm2s_sg.state_r» s ≠ 0 → Gate.n_mm2s_sg_active s = true) ∧
(Gate.«n_s2mm_sg.state_r» s ≠ 0 → Gate.n_s2mm_sg_active s = true)
