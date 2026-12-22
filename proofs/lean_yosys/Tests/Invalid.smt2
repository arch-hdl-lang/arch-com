(declare-sort |Bad_s| 0)
(declare-fun |Bad#0| (|Bad_s|) (_ BitVec 4))
(define-fun |Bad_n y| ((s |Bad_s|)) (_ BitVec 4) ((_ extract 4 1) (|Bad#0| s)))
