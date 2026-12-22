(set-logic QF_FPBV)
; A fused calculation retains the residual that separate rounding loses.
(define-fun a () Float32 ((_ to_fp 8 24) #x3f800001))
(define-fun b () Float32 ((_ to_fp 8 24) #x3f7ffffe))
(define-fun c () Float32 ((_ to_fp 8 24) #xbf800000))
(assert (distinct (fp.fma RNE a b c) (fp.add RNE (fp.mul RNE a b) c)))
(check-sat)
