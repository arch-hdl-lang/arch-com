(declare-sort |Bad_s| 0)
(declare-fun |Bad#0#0| (|Bad_s|) (Array (_ BitVec 4) (_ BitVec 8)))
(define-fun |Bad#0#1| ((s |Bad_s|)) (Array (_ BitVec 4) (_ BitVec 8))
  (store (|Bad#0#0| s) #x00 #x15))
