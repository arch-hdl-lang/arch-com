(set-logic QF_BV)
; SAT: extracting bit 0 from #x01 yields #b1, not #b0.
(assert (not (= ((_ extract 0 0) #x01) #b0)))
(check-sat)
