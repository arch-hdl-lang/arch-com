(set-logic QF_BV)
;   _auto_thread_t0_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S0_wait_until && m_0_ar_valid |=> _t0_state == _t0_S1_dispatch)
;   _auto_thread_t0_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S1_dispatch && m_0_r_ready && _t0_loop_cnt_0 < 16'(rd_len[0]) |=> _t0_state == _t0_S1_dispatch)
;   _auto_thread_t0_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S1_dispatch && m_0_r_ready && _t0_loop_cnt_0 >= 16'(rd_len[0]) |=> _t0_state == _t0_S0_wait_until)
;   _auto_thread_t1_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S0_wait_until && m_0_aw_valid && !(m_0_w_valid && m_0_w_last) |=> _t1_state == _t1_S1_wait_until)
;   _auto_thread_t1_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S0_wait_until && m_0_aw_valid && m_0_w_valid && m_0_w_last |=> _t1_state == _t1_S2_wait_until)
;   _auto_thread_t1_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S1_wait_until && m_0_w_valid && m_0_w_last && !m_0_b_ready |=> _t1_state == _t1_S2_wait_until)
;   _auto_thread_t1_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S1_wait_until && m_0_w_valid && m_0_w_last && m_0_b_ready |=> _t1_state == _t1_S0_wait_until)
;   _auto_thread_t1_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S2_wait_until && m_0_b_ready && !m_0_aw_valid |=> _t1_state == _t1_S0_wait_until)
;   _auto_thread_t1_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S2_wait_until && m_0_b_ready && m_0_aw_valid |=> _t1_state == _t1_S1_wait_until)
;   _auto_thread_t2_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S0_wait_until && m_1_ar_valid |=> _t2_state == _t2_S1_dispatch)
;   _auto_thread_t2_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S1_dispatch && m_1_r_ready && _t2_loop_cnt_0 < 16'(rd_len[1]) |=> _t2_state == _t2_S1_dispatch)
;   _auto_thread_t2_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S1_dispatch && m_1_r_ready && _t2_loop_cnt_0 >= 16'(rd_len[1]) |=> _t2_state == _t2_S0_wait_until)
;   _auto_thread_t3_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S0_wait_until && m_1_aw_valid && !(m_1_w_valid && m_1_w_last) |=> _t3_state == _t3_S1_wait_until)
;   _auto_thread_t3_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S0_wait_until && m_1_aw_valid && m_1_w_valid && m_1_w_last |=> _t3_state == _t3_S2_wait_until)
;   _auto_thread_t3_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S1_wait_until && m_1_w_valid && m_1_w_last && !m_1_b_ready |=> _t3_state == _t3_S2_wait_until)
;   _auto_thread_t3_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S1_wait_until && m_1_w_valid && m_1_w_last && m_1_b_ready |=> _t3_state == _t3_S0_wait_until)
;   _auto_thread_t3_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S2_wait_until && m_1_b_ready && !m_1_aw_valid |=> _t3_state == _t3_S0_wait_until)
;   _auto_thread_t3_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S2_wait_until && m_1_b_ready && m_1_aw_valid |=> _t3_state == _t3_S1_wait_until)
;   _auto_thread_t4_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S0_wait_until && m_2_ar_valid |=> _t4_state == _t4_S1_dispatch)
;   _auto_thread_t4_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S1_dispatch && m_2_r_ready && _t4_loop_cnt_0 < 16'(rd_len[2]) |=> _t4_state == _t4_S1_dispatch)
;   _auto_thread_t4_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S1_dispatch && m_2_r_ready && _t4_loop_cnt_0 >= 16'(rd_len[2]) |=> _t4_state == _t4_S0_wait_until)
;   _auto_thread_t5_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S0_wait_until && m_2_aw_valid && !(m_2_w_valid && m_2_w_last) |=> _t5_state == _t5_S1_wait_until)
;   _auto_thread_t5_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S0_wait_until && m_2_aw_valid && m_2_w_valid && m_2_w_last |=> _t5_state == _t5_S2_wait_until)
;   _auto_thread_t5_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S1_wait_until && m_2_w_valid && m_2_w_last && !m_2_b_ready |=> _t5_state == _t5_S2_wait_until)
;   _auto_thread_t5_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S1_wait_until && m_2_w_valid && m_2_w_last && m_2_b_ready |=> _t5_state == _t5_S0_wait_until)
;   _auto_thread_t5_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S2_wait_until && m_2_b_ready && !m_2_aw_valid |=> _t5_state == _t5_S0_wait_until)
;   _auto_thread_t5_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S2_wait_until && m_2_b_ready && m_2_aw_valid |=> _t5_state == _t5_S1_wait_until)
; SMT-LIBv2 description generated by Yosys 0.67+post (git sha1 b8e7da6f40ae8f552c116bf6c359b07c6533e159, Release, AppleClang clang++ 21.0.0.21000099)
; yosys-smt2-stbv
; yosys-smt2-module Nic400DefaultSlave
(define-sort |Nic400DefaultSlave_s| () (_ BitVec 606))
(define-fun |Nic400DefaultSlave_is| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) state) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1417"], "smtname": 0, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 16 1) state)) ; $auto$async2sync.cc:253:execute$1417
(define-fun |Nic400DefaultSlave#1| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 17 17) state)) ; \rst
(define-fun |Nic400DefaultSlave#2| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#0| state) #b0000000000000000)) ; \_threads._t0_loop_cnt_0
; yosys-smt2-wire _threads._t0_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t0_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#2| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1405"], "smtname": 3, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#3| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 18 18) state)) ; $auto$async2sync.cc:253:execute$1405
(define-fun |Nic400DefaultSlave#4| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvand (|Nic400DefaultSlave#1| state) (|Nic400DefaultSlave#3| state))) ; \_threads._t0_state
; yosys-smt2-wire _threads._t0_state 1
(define-fun |Nic400DefaultSlave_n _threads._t0_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1407"], "smtname": 5, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#5| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 20 19) state)) ; $auto$async2sync.cc:253:execute$1407
(define-fun |Nic400DefaultSlave#6| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#5| state) #b00)) ; \_threads._t1_state
; yosys-smt2-wire _threads._t1_state 2
(define-fun |Nic400DefaultSlave_n _threads._t1_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#6| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1419"], "smtname": 7, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#7| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 36 21) state)) ; $auto$async2sync.cc:253:execute$1419
(define-fun |Nic400DefaultSlave#8| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#7| state) #b0000000000000000)) ; \_threads._t2_loop_cnt_0
; yosys-smt2-wire _threads._t2_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t2_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#8| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1409"], "smtname": 9, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#9| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 37 37) state)) ; $auto$async2sync.cc:253:execute$1409
(define-fun |Nic400DefaultSlave#10| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvand (|Nic400DefaultSlave#1| state) (|Nic400DefaultSlave#9| state))) ; \_threads._t2_state
; yosys-smt2-wire _threads._t2_state 1
(define-fun |Nic400DefaultSlave_n _threads._t2_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1411"], "smtname": 11, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#11| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 39 38) state)) ; $auto$async2sync.cc:253:execute$1411
(define-fun |Nic400DefaultSlave#12| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#11| state) #b00)) ; \_threads._t3_state
; yosys-smt2-wire _threads._t3_state 2
(define-fun |Nic400DefaultSlave_n _threads._t3_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#12| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1421"], "smtname": 13, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#13| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 55 40) state)) ; $auto$async2sync.cc:253:execute$1421
(define-fun |Nic400DefaultSlave#14| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#13| state) #b0000000000000000)) ; \_threads._t4_loop_cnt_0
; yosys-smt2-wire _threads._t4_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t4_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#14| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1413"], "smtname": 15, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#15| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 56 56) state)) ; $auto$async2sync.cc:253:execute$1413
(define-fun |Nic400DefaultSlave#16| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvand (|Nic400DefaultSlave#1| state) (|Nic400DefaultSlave#15| state))) ; \_threads._t4_state
; yosys-smt2-wire _threads._t4_state 1
(define-fun |Nic400DefaultSlave_n _threads._t4_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1415"], "smtname": 17, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#17| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 58 57) state)) ; $auto$async2sync.cc:253:execute$1415
(define-fun |Nic400DefaultSlave#18| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#17| state) #b00)) ; \_threads._t5_state
; yosys-smt2-wire _threads._t5_state 2
(define-fun |Nic400DefaultSlave_n _threads._t5_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#18| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1405 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1405| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#3| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1407 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1407| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#5| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1409 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1409| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#9| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1411 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1411| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#11| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1413 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1413| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#15| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1415 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1415| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#17| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1417 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1417| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#0| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1419 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1419| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#7| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1421 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1421| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#13| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1425"], "smtname": 19, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#19| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 66 59) state)) ; $auto$async2sync.cc:253:execute$1425
; yosys-smt2-register $auto$async2sync.cc:253:execute$1425 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1425| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#19| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1431"], "smtname": 20, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#20| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 74 67) state)) ; $auto$async2sync.cc:253:execute$1431
; yosys-smt2-register $auto$async2sync.cc:253:execute$1431 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1431| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#20| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1437"], "smtname": 21, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#21| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 82 75) state)) ; $auto$async2sync.cc:253:execute$1437
; yosys-smt2-register $auto$async2sync.cc:253:execute$1437 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1437| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#21| state))
; yosys-smt2-wire _threads.post_auto_thread_t0_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1))
(define-fun |Nic400DefaultSlave#22| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#4| state))) ; \_threads.post_auto_thread_t0_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t0_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t0_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1))
(define-fun |Nic400DefaultSlave#23| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#6| state) #b10)) ; \_threads.post_auto_thread_t1_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#23| state))
(define-fun |Nic400DefaultSlave#24| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#6| state) #b01)) ; \_threads.post_auto_thread_t1_wait_until_s0_pending
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#24| state))
(define-fun |Nic400DefaultSlave#25| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#6| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#6| state)) #b1)))) ; \_threads.post_auto_thread_t1_wait_until_s1_complete
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#25| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#23| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#24| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#25| state))
; yosys-smt2-wire _threads.post_auto_thread_t2_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1))
(define-fun |Nic400DefaultSlave#26| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#10| state))) ; \_threads.post_auto_thread_t2_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t2_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#26| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t2_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1))
(define-fun |Nic400DefaultSlave#27| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#12| state) #b10)) ; \_threads.post_auto_thread_t3_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#27| state))
(define-fun |Nic400DefaultSlave#28| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#12| state) #b01)) ; \_threads.post_auto_thread_t3_wait_until_s0_pending
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#28| state))
(define-fun |Nic400DefaultSlave#29| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#12| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#12| state)) #b1)))) ; \_threads.post_auto_thread_t3_wait_until_s1_complete
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#29| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#27| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#28| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#29| state))
; yosys-smt2-wire _threads.post_auto_thread_t4_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1))
(define-fun |Nic400DefaultSlave#30| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#16| state))) ; \_threads.post_auto_thread_t4_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t4_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#30| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t4_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1))
(define-fun |Nic400DefaultSlave#31| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#18| state) #b10)) ; \_threads.post_auto_thread_t5_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#31| state))
(define-fun |Nic400DefaultSlave#32| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#18| state) #b01)) ; \_threads.post_auto_thread_t5_wait_until_s0_pending
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#32| state))
(define-fun |Nic400DefaultSlave#33| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#18| state)) #b1)))) ; \_threads.post_auto_thread_t5_wait_until_s1_complete
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#33| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#31| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#32| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#33| state))
(define-fun |Nic400DefaultSlave#34| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:433$580_Y
(define-fun |Nic400DefaultSlave#35| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 83 83) state) #b1)) ; \m_r_ready [0]
(define-fun |Nic400DefaultSlave#36| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#34| state) false) (or  (|Nic400DefaultSlave#35| state) false))) ; $flatten\_threads.$logic_and$probes.v:433$581_Y
(define-fun |Nic400DefaultSlave#37| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#21| state) #b00000000)) ; \_threads.rd_len [7:0]
(define-fun |Nic400DefaultSlave#38| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#2| state) (concat #b00000000 (|Nic400DefaultSlave#37| state)))) ; $flatten\_threads.$lt$probes.v:327$515_Y
(define-fun |Nic400DefaultSlave#39| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#36| state) false) (or  (|Nic400DefaultSlave#38| state) false))) ; \_threads.pre_auto_thread_t0_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t0_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#39| state))
(define-fun |Nic400DefaultSlave#40| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#2| state) (concat #b00000000 (|Nic400DefaultSlave#37| state)))) ; $flatten\_threads.$ge$probes.v:329$517_Y
(define-fun |Nic400DefaultSlave#41| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#36| state) false) (or  (|Nic400DefaultSlave#40| state) false))) ; \_threads.pre_auto_thread_t0_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t0_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#41| state))
(define-fun |Nic400DefaultSlave#42| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:431$576_Y
(define-fun |Nic400DefaultSlave#43| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 84 84) state) #b1)) ; \m_ar_valid [0]
(define-fun |Nic400DefaultSlave#44| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#42| state) false) (or  (|Nic400DefaultSlave#43| state) false))) ; \_threads.pre_auto_thread_t0_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t0_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#44| state))
(define-fun |Nic400DefaultSlave#45| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#25| state) false))) ; $flatten\_threads.$logic_and$probes.v:437$592_Y
(define-fun |Nic400DefaultSlave#46| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 85 85) state) #b1)) ; \m_aw_valid [0]
(define-fun |Nic400DefaultSlave#47| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#45| state) false) (or  (|Nic400DefaultSlave#46| state) false))) ; $flatten\_threads.$logic_and$probes.v:437$593_Y
(define-fun |Nic400DefaultSlave#48| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 86 86) state) #b1)) ; \m_w_valid [0]
(define-fun |Nic400DefaultSlave#49| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#47| state) false) (or  (|Nic400DefaultSlave#48| state) false))) ; $flatten\_threads.$logic_and$probes.v:439$601_Y
(define-fun |Nic400DefaultSlave#50| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 87 87) state) #b1)) ; \m_w_last [0]
(define-fun |Nic400DefaultSlave#51| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#49| state) false) (or  (|Nic400DefaultSlave#50| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#51| state))
(define-fun |Nic400DefaultSlave#52| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#48| state) false) (or  (|Nic400DefaultSlave#50| state) false))) ; $flatten\_threads.$logic_and$probes.v:336$520_Y
(define-fun |Nic400DefaultSlave#53| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#52| state) false))) ; $flatten\_threads.$logic_not$probes.v:437$595_Y
(define-fun |Nic400DefaultSlave#54| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#47| state) false) (or  (|Nic400DefaultSlave#53| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#54| state))
(define-fun |Nic400DefaultSlave#55| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#24| state) false))) ; $flatten\_threads.$logic_and$probes.v:441$605_Y
(define-fun |Nic400DefaultSlave#56| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#55| state) false) (or  (|Nic400DefaultSlave#48| state) false))) ; $flatten\_threads.$logic_and$probes.v:441$606_Y
(define-fun |Nic400DefaultSlave#57| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#56| state) false) (or  (|Nic400DefaultSlave#50| state) false))) ; $flatten\_threads.$logic_and$probes.v:441$607_Y
(define-fun |Nic400DefaultSlave#58| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 88 88) state) #b1)) ; \m_b_ready [0]
(define-fun |Nic400DefaultSlave#59| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#57| state) false) (or  (|Nic400DefaultSlave#58| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#59| state))
(define-fun |Nic400DefaultSlave#60| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#58| state) false))) ; $flatten\_threads.$logic_not$probes.v:441$608_Y
(define-fun |Nic400DefaultSlave#61| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#57| state) false) (or  (|Nic400DefaultSlave#60| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#61| state))
(define-fun |Nic400DefaultSlave#62| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#23| state) false))) ; $flatten\_threads.$logic_and$probes.v:445$618_Y
(define-fun |Nic400DefaultSlave#63| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#62| state) false) (or  (|Nic400DefaultSlave#58| state) false))) ; $flatten\_threads.$logic_and$probes.v:445$619_Y
(define-fun |Nic400DefaultSlave#64| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#63| state) false) (or  (|Nic400DefaultSlave#46| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#64| state))
(define-fun |Nic400DefaultSlave#65| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#46| state) false))) ; $flatten\_threads.$logic_not$probes.v:445$620_Y
(define-fun |Nic400DefaultSlave#66| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#63| state) false) (or  (|Nic400DefaultSlave#65| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#66| state))
(define-fun |Nic400DefaultSlave#67| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:451$633_Y
(define-fun |Nic400DefaultSlave#68| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 89 89) state) #b1)) ; \m_r_ready [1]
(define-fun |Nic400DefaultSlave#69| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#67| state) false) (or  (|Nic400DefaultSlave#68| state) false))) ; $flatten\_threads.$logic_and$probes.v:451$634_Y
(define-fun |Nic400DefaultSlave#70| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#20| state) #b00000000)) ; \_threads.rd_len [15:8]
(define-fun |Nic400DefaultSlave#71| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#8| state) (concat #b00000000 (|Nic400DefaultSlave#70| state)))) ; $flatten\_threads.$lt$probes.v:364$540_Y
(define-fun |Nic400DefaultSlave#72| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#69| state) false) (or  (|Nic400DefaultSlave#71| state) false))) ; \_threads.pre_auto_thread_t2_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t2_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#72| state))
(define-fun |Nic400DefaultSlave#73| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#8| state) (concat #b00000000 (|Nic400DefaultSlave#70| state)))) ; $flatten\_threads.$ge$probes.v:366$542_Y
(define-fun |Nic400DefaultSlave#74| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#69| state) false) (or  (|Nic400DefaultSlave#73| state) false))) ; \_threads.pre_auto_thread_t2_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t2_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#74| state))
(define-fun |Nic400DefaultSlave#75| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#26| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:449$629_Y
(define-fun |Nic400DefaultSlave#76| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 90 90) state) #b1)) ; \m_ar_valid [1]
(define-fun |Nic400DefaultSlave#77| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#75| state) false) (or  (|Nic400DefaultSlave#76| state) false))) ; \_threads.pre_auto_thread_t2_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t2_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#77| state))
(define-fun |Nic400DefaultSlave#78| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#29| state) false))) ; $flatten\_threads.$logic_and$probes.v:455$645_Y
(define-fun |Nic400DefaultSlave#79| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 91 91) state) #b1)) ; \m_aw_valid [1]
(define-fun |Nic400DefaultSlave#80| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#78| state) false) (or  (|Nic400DefaultSlave#79| state) false))) ; $flatten\_threads.$logic_and$probes.v:455$646_Y
(define-fun |Nic400DefaultSlave#81| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 92 92) state) #b1)) ; \m_w_valid [1]
(define-fun |Nic400DefaultSlave#82| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#80| state) false) (or  (|Nic400DefaultSlave#81| state) false))) ; $flatten\_threads.$logic_and$probes.v:457$654_Y
(define-fun |Nic400DefaultSlave#83| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 93 93) state) #b1)) ; \m_w_last [1]
(define-fun |Nic400DefaultSlave#84| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#82| state) false) (or  (|Nic400DefaultSlave#83| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#84| state))
(define-fun |Nic400DefaultSlave#85| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#81| state) false) (or  (|Nic400DefaultSlave#83| state) false))) ; $flatten\_threads.$logic_and$probes.v:373$545_Y
(define-fun |Nic400DefaultSlave#86| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#85| state) false))) ; $flatten\_threads.$logic_not$probes.v:455$648_Y
(define-fun |Nic400DefaultSlave#87| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#80| state) false) (or  (|Nic400DefaultSlave#86| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#87| state))
(define-fun |Nic400DefaultSlave#88| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#28| state) false))) ; $flatten\_threads.$logic_and$probes.v:459$658_Y
(define-fun |Nic400DefaultSlave#89| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#88| state) false) (or  (|Nic400DefaultSlave#81| state) false))) ; $flatten\_threads.$logic_and$probes.v:459$659_Y
(define-fun |Nic400DefaultSlave#90| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#89| state) false) (or  (|Nic400DefaultSlave#83| state) false))) ; $flatten\_threads.$logic_and$probes.v:459$660_Y
(define-fun |Nic400DefaultSlave#91| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 94 94) state) #b1)) ; \m_b_ready [1]
(define-fun |Nic400DefaultSlave#92| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#90| state) false) (or  (|Nic400DefaultSlave#91| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#92| state))
(define-fun |Nic400DefaultSlave#93| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#91| state) false))) ; $flatten\_threads.$logic_not$probes.v:459$661_Y
(define-fun |Nic400DefaultSlave#94| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#90| state) false) (or  (|Nic400DefaultSlave#93| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#94| state))
(define-fun |Nic400DefaultSlave#95| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#27| state) false))) ; $flatten\_threads.$logic_and$probes.v:463$671_Y
(define-fun |Nic400DefaultSlave#96| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#95| state) false) (or  (|Nic400DefaultSlave#91| state) false))) ; $flatten\_threads.$logic_and$probes.v:463$672_Y
(define-fun |Nic400DefaultSlave#97| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#96| state) false) (or  (|Nic400DefaultSlave#79| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#97| state))
(define-fun |Nic400DefaultSlave#98| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#79| state) false))) ; $flatten\_threads.$logic_not$probes.v:463$673_Y
(define-fun |Nic400DefaultSlave#99| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#96| state) false) (or  (|Nic400DefaultSlave#98| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#99| state))
(define-fun |Nic400DefaultSlave#100| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:469$686_Y
(define-fun |Nic400DefaultSlave#101| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 95 95) state) #b1)) ; \m_r_ready [2]
(define-fun |Nic400DefaultSlave#102| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#100| state) false) (or  (|Nic400DefaultSlave#101| state) false))) ; $flatten\_threads.$logic_and$probes.v:469$687_Y
(define-fun |Nic400DefaultSlave#103| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#19| state) #b00000000)) ; \_threads.rd_len [23:16]
(define-fun |Nic400DefaultSlave#104| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#14| state) (concat #b00000000 (|Nic400DefaultSlave#103| state)))) ; $flatten\_threads.$lt$probes.v:401$565_Y
(define-fun |Nic400DefaultSlave#105| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#102| state) false) (or  (|Nic400DefaultSlave#104| state) false))) ; \_threads.pre_auto_thread_t4_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t4_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#105| state))
(define-fun |Nic400DefaultSlave#106| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#14| state) (concat #b00000000 (|Nic400DefaultSlave#103| state)))) ; $flatten\_threads.$ge$probes.v:403$567_Y
(define-fun |Nic400DefaultSlave#107| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#102| state) false) (or  (|Nic400DefaultSlave#106| state) false))) ; \_threads.pre_auto_thread_t4_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t4_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#107| state))
(define-fun |Nic400DefaultSlave#108| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#30| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:467$682_Y
(define-fun |Nic400DefaultSlave#109| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 96 96) state) #b1)) ; \m_ar_valid [2]
(define-fun |Nic400DefaultSlave#110| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#108| state) false) (or  (|Nic400DefaultSlave#109| state) false))) ; \_threads.pre_auto_thread_t4_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t4_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#110| state))
(define-fun |Nic400DefaultSlave#111| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#33| state) false))) ; $flatten\_threads.$logic_and$probes.v:473$698_Y
(define-fun |Nic400DefaultSlave#112| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 97 97) state) #b1)) ; \m_aw_valid [2]
(define-fun |Nic400DefaultSlave#113| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#111| state) false) (or  (|Nic400DefaultSlave#112| state) false))) ; $flatten\_threads.$logic_and$probes.v:473$699_Y
(define-fun |Nic400DefaultSlave#114| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 98 98) state) #b1)) ; \m_w_valid [2]
(define-fun |Nic400DefaultSlave#115| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#113| state) false) (or  (|Nic400DefaultSlave#114| state) false))) ; $flatten\_threads.$logic_and$probes.v:475$707_Y
(define-fun |Nic400DefaultSlave#116| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 99 99) state) #b1)) ; \m_w_last [2]
(define-fun |Nic400DefaultSlave#117| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#115| state) false) (or  (|Nic400DefaultSlave#116| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#117| state))
(define-fun |Nic400DefaultSlave#118| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#114| state) false) (or  (|Nic400DefaultSlave#116| state) false))) ; $flatten\_threads.$logic_and$probes.v:410$570_Y
(define-fun |Nic400DefaultSlave#119| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#118| state) false))) ; $flatten\_threads.$logic_not$probes.v:473$701_Y
(define-fun |Nic400DefaultSlave#120| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#113| state) false) (or  (|Nic400DefaultSlave#119| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#120| state))
(define-fun |Nic400DefaultSlave#121| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#32| state) false))) ; $flatten\_threads.$logic_and$probes.v:477$711_Y
(define-fun |Nic400DefaultSlave#122| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#121| state) false) (or  (|Nic400DefaultSlave#114| state) false))) ; $flatten\_threads.$logic_and$probes.v:477$712_Y
(define-fun |Nic400DefaultSlave#123| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#122| state) false) (or  (|Nic400DefaultSlave#116| state) false))) ; $flatten\_threads.$logic_and$probes.v:477$713_Y
(define-fun |Nic400DefaultSlave#124| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 100 100) state) #b1)) ; \m_b_ready [2]
(define-fun |Nic400DefaultSlave#125| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#123| state) false) (or  (|Nic400DefaultSlave#124| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#125| state))
(define-fun |Nic400DefaultSlave#126| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#124| state) false))) ; $flatten\_threads.$logic_not$probes.v:477$714_Y
(define-fun |Nic400DefaultSlave#127| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#123| state) false) (or  (|Nic400DefaultSlave#126| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#127| state))
(define-fun |Nic400DefaultSlave#128| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) false) (or  (|Nic400DefaultSlave#31| state) false))) ; $flatten\_threads.$logic_and$probes.v:481$724_Y
(define-fun |Nic400DefaultSlave#129| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#128| state) false) (or  (|Nic400DefaultSlave#124| state) false))) ; $flatten\_threads.$logic_and$probes.v:481$725_Y
(define-fun |Nic400DefaultSlave#130| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#129| state) false) (or  (|Nic400DefaultSlave#112| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#130| state))
(define-fun |Nic400DefaultSlave#131| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#112| state) false))) ; $flatten\_threads.$logic_not$probes.v:481$726_Y
(define-fun |Nic400DefaultSlave#132| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#129| state) false) (or  (|Nic400DefaultSlave#131| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#132| state))
; yosys-smt2-wire _threads.rd_len 24
(define-fun |Nic400DefaultSlave_n _threads.rd_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (concat (|Nic400DefaultSlave#103| state) (concat (|Nic400DefaultSlave#70| state) (|Nic400DefaultSlave#37| state))))
(define-fun |Nic400DefaultSlave#133| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 101 101) state) #b1)) ; \clk
; yosys-smt2-input clk 1
; yosys-smt2-wire clk 1
; yosys-smt2-clock clk posedge
; yosys-smt2-witness {"offset": 0, "path": ["\\clk"], "smtname": "clk", "smtoffset": 0, "type": "posedge", "width": 1}
; yosys-smt2-witness {"offset": 0, "path": ["\\clk"], "smtname": "clk", "smtoffset": 0, "type": "input", "width": 1}
(define-fun |Nic400DefaultSlave_n clk| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#133| state))
(define-fun |Nic400DefaultSlave#134| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 197 102) state)) ; \m_ar_addr
; yosys-smt2-input m_ar_addr 96
; yosys-smt2-wire m_ar_addr 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_addr"], "smtname": "m_ar_addr", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_ar_addr| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#134| state))
(define-fun |Nic400DefaultSlave#135| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) ((_ extract 203 198) state)) ; \m_ar_burst
; yosys-smt2-input m_ar_burst 6
; yosys-smt2-wire m_ar_burst 6
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_burst"], "smtname": "m_ar_burst", "smtoffset": 0, "type": "input", "width": 6}
(define-fun |Nic400DefaultSlave_n m_ar_burst| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) (|Nic400DefaultSlave#135| state))
(define-fun |Nic400DefaultSlave#136| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 215 204) state)) ; \m_ar_cache
; yosys-smt2-input m_ar_cache 12
; yosys-smt2-wire m_ar_cache 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_cache"], "smtname": "m_ar_cache", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_cache| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#136| state))
(define-fun |Nic400DefaultSlave#137| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) ((_ extract 230 216) state)) ; \m_ar_id
; yosys-smt2-input m_ar_id 15
; yosys-smt2-wire m_ar_id 15
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_id"], "smtname": "m_ar_id", "smtoffset": 0, "type": "input", "width": 15}
(define-fun |Nic400DefaultSlave_n m_ar_id| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) (|Nic400DefaultSlave#137| state))
(define-fun |Nic400DefaultSlave#138| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) ((_ extract 254 231) state)) ; \m_ar_len
; yosys-smt2-input m_ar_len 24
; yosys-smt2-wire m_ar_len 24
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_len"], "smtname": "m_ar_len", "smtoffset": 0, "type": "input", "width": 24}
(define-fun |Nic400DefaultSlave_n m_ar_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (|Nic400DefaultSlave#138| state))
(define-fun |Nic400DefaultSlave#139| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) ((_ extract 257 255) state)) ; \m_ar_lock
; yosys-smt2-input m_ar_lock 3
; yosys-smt2-wire m_ar_lock 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_lock"], "smtname": "m_ar_lock", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_ar_lock| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (|Nic400DefaultSlave#139| state))
(define-fun |Nic400DefaultSlave#140| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 266 258) state)) ; \m_ar_prot
; yosys-smt2-input m_ar_prot 9
; yosys-smt2-wire m_ar_prot 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_prot"], "smtname": "m_ar_prot", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_ar_prot| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#140| state))
(define-fun |Nic400DefaultSlave#141| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 278 267) state)) ; \m_ar_qos
; yosys-smt2-input m_ar_qos 12
; yosys-smt2-wire m_ar_qos 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_qos"], "smtname": "m_ar_qos", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_qos| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#141| state))
(define-fun |Nic400DefaultSlave#142| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 290 279) state)) ; \m_ar_region
; yosys-smt2-input m_ar_region 12
; yosys-smt2-wire m_ar_region 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_region"], "smtname": "m_ar_region", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_region| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#142| state))
(define-fun |Nic400DefaultSlave#143| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 299 291) state)) ; \m_ar_size
; yosys-smt2-input m_ar_size 9
; yosys-smt2-wire m_ar_size 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_size"], "smtname": "m_ar_size", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_ar_size| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#143| state))
; yosys-smt2-input m_ar_valid 3
; yosys-smt2-wire m_ar_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_valid"], "smtname": "m_ar_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_ar_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#109| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#76| state) #b1 #b0) (ite (|Nic400DefaultSlave#43| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#144| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 395 300) state)) ; \m_aw_addr
; yosys-smt2-input m_aw_addr 96
; yosys-smt2-wire m_aw_addr 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_addr"], "smtname": "m_aw_addr", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_aw_addr| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#144| state))
(define-fun |Nic400DefaultSlave#145| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) ((_ extract 401 396) state)) ; \m_aw_burst
; yosys-smt2-input m_aw_burst 6
; yosys-smt2-wire m_aw_burst 6
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_burst"], "smtname": "m_aw_burst", "smtoffset": 0, "type": "input", "width": 6}
(define-fun |Nic400DefaultSlave_n m_aw_burst| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) (|Nic400DefaultSlave#145| state))
(define-fun |Nic400DefaultSlave#146| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 413 402) state)) ; \m_aw_cache
; yosys-smt2-input m_aw_cache 12
; yosys-smt2-wire m_aw_cache 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_cache"], "smtname": "m_aw_cache", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_cache| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#146| state))
(define-fun |Nic400DefaultSlave#147| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) ((_ extract 428 414) state)) ; \m_aw_id
; yosys-smt2-input m_aw_id 15
; yosys-smt2-wire m_aw_id 15
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_id"], "smtname": "m_aw_id", "smtoffset": 0, "type": "input", "width": 15}
(define-fun |Nic400DefaultSlave_n m_aw_id| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) (|Nic400DefaultSlave#147| state))
(define-fun |Nic400DefaultSlave#148| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) ((_ extract 452 429) state)) ; \m_aw_len
; yosys-smt2-input m_aw_len 24
; yosys-smt2-wire m_aw_len 24
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_len"], "smtname": "m_aw_len", "smtoffset": 0, "type": "input", "width": 24}
(define-fun |Nic400DefaultSlave_n m_aw_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (|Nic400DefaultSlave#148| state))
(define-fun |Nic400DefaultSlave#149| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) ((_ extract 455 453) state)) ; \m_aw_lock
; yosys-smt2-input m_aw_lock 3
; yosys-smt2-wire m_aw_lock 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_lock"], "smtname": "m_aw_lock", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_aw_lock| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (|Nic400DefaultSlave#149| state))
(define-fun |Nic400DefaultSlave#150| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 464 456) state)) ; \m_aw_prot
; yosys-smt2-input m_aw_prot 9
; yosys-smt2-wire m_aw_prot 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_prot"], "smtname": "m_aw_prot", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_aw_prot| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#150| state))
(define-fun |Nic400DefaultSlave#151| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 476 465) state)) ; \m_aw_qos
; yosys-smt2-input m_aw_qos 12
; yosys-smt2-wire m_aw_qos 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_qos"], "smtname": "m_aw_qos", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_qos| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#151| state))
(define-fun |Nic400DefaultSlave#152| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 488 477) state)) ; \m_aw_region
; yosys-smt2-input m_aw_region 12
; yosys-smt2-wire m_aw_region 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_region"], "smtname": "m_aw_region", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_region| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#152| state))
(define-fun |Nic400DefaultSlave#153| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 497 489) state)) ; \m_aw_size
; yosys-smt2-input m_aw_size 9
; yosys-smt2-wire m_aw_size 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_size"], "smtname": "m_aw_size", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_aw_size| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#153| state))
; yosys-smt2-input m_aw_valid 3
; yosys-smt2-wire m_aw_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_valid"], "smtname": "m_aw_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_aw_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#112| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#79| state) #b1 #b0) (ite (|Nic400DefaultSlave#46| state) #b1 #b0))))
; yosys-smt2-input m_b_ready 3
; yosys-smt2-wire m_b_ready 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_b_ready"], "smtname": "m_b_ready", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_b_ready| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#124| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#91| state) #b1 #b0) (ite (|Nic400DefaultSlave#58| state) #b1 #b0))))
; yosys-smt2-input m_r_ready 3
; yosys-smt2-wire m_r_ready 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_r_ready"], "smtname": "m_r_ready", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_r_ready| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#101| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#68| state) #b1 #b0) (ite (|Nic400DefaultSlave#35| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#154| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 593 498) state)) ; \m_w_data
; yosys-smt2-input m_w_data 96
; yosys-smt2-wire m_w_data 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_data"], "smtname": "m_w_data", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_w_data| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#154| state))
; yosys-smt2-input m_w_last 3
; yosys-smt2-wire m_w_last 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_last"], "smtname": "m_w_last", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_w_last| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#116| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#83| state) #b1 #b0) (ite (|Nic400DefaultSlave#50| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#155| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 605 594) state)) ; \m_w_strb
; yosys-smt2-input m_w_strb 12
; yosys-smt2-wire m_w_strb 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_strb"], "smtname": "m_w_strb", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_w_strb| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#155| state))
; yosys-smt2-input m_w_valid 3
; yosys-smt2-wire m_w_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_valid"], "smtname": "m_w_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_w_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#114| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#81| state) #b1 #b0) (ite (|Nic400DefaultSlave#48| state) #b1 #b0))))
; yosys-smt2-input rst 1
; yosys-smt2-wire rst 1
; yosys-smt2-witness {"offset": 0, "path": ["\\rst"], "smtname": "rst", "smtoffset": 0, "type": "input", "width": 1}
(define-fun |Nic400DefaultSlave_n rst| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1))
(define-fun |Nic400DefaultSlave#156| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#43| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1) false))) ; $logic_and$probes.v:587$376_Y
(define-fun |Nic400DefaultSlave#157| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#156| state) ((_ extract 7 0) (|Nic400DefaultSlave#138| state)) (|Nic400DefaultSlave#37| state))) ; $0\rd_len[7:0]
(define-fun |Nic400DefaultSlave#158| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#157| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1474
(define-fun |Nic400DefaultSlave#159| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#76| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#26| state)) #b1) false))) ; $logic_and$probes.v:601$380_Y
(define-fun |Nic400DefaultSlave#160| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#159| state) ((_ extract 15 8) (|Nic400DefaultSlave#138| state)) (|Nic400DefaultSlave#70| state))) ; $0\rd_len[15:8]
(define-fun |Nic400DefaultSlave#161| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#160| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1478
(define-fun |Nic400DefaultSlave#162| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#109| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#30| state)) #b1) false))) ; $logic_and$probes.v:615$384_Y
(define-fun |Nic400DefaultSlave#163| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#162| state) ((_ extract 23 16) (|Nic400DefaultSlave#138| state)) (|Nic400DefaultSlave#103| state))) ; $0\rd_len[23:16]
(define-fun |Nic400DefaultSlave#164| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#163| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1472
(define-fun |Nic400DefaultSlave#165| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#112| state) #b01 (|Nic400DefaultSlave#18| state))) ; $flatten\_threads.$procmux$945_Y
(define-fun |Nic400DefaultSlave#166| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#118| state) #b10 (|Nic400DefaultSlave#165| state))) ; $flatten\_threads.$procmux$947_Y
(define-fun |Nic400DefaultSlave#167| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#112| state) (|Nic400DefaultSlave#166| state) (|Nic400DefaultSlave#165| state))) ; $flatten\_threads.$procmux$949_Y
(define-fun |Nic400DefaultSlave#168| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#33| state) (|Nic400DefaultSlave#167| state) (|Nic400DefaultSlave#18| state))) ; $flatten\_threads.$procmux$951_Y
(define-fun |Nic400DefaultSlave#169| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#118| state) #b10 (|Nic400DefaultSlave#168| state))) ; $flatten\_threads.$procmux$953_Y
(define-fun |Nic400DefaultSlave#170| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#124| state) #b00 (|Nic400DefaultSlave#169| state))) ; $flatten\_threads.$procmux$955_Y
(define-fun |Nic400DefaultSlave#171| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#118| state) (|Nic400DefaultSlave#170| state) (|Nic400DefaultSlave#169| state))) ; $flatten\_threads.$procmux$957_Y
(define-fun |Nic400DefaultSlave#172| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#32| state) (|Nic400DefaultSlave#171| state) (|Nic400DefaultSlave#168| state))) ; $flatten\_threads.$procmux$959_Y
(define-fun |Nic400DefaultSlave#173| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#124| state) #b00 (|Nic400DefaultSlave#172| state))) ; $flatten\_threads.$procmux$961_Y
(define-fun |Nic400DefaultSlave#174| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#112| state) #b01 (|Nic400DefaultSlave#173| state))) ; $flatten\_threads.$procmux$963_Y
(define-fun |Nic400DefaultSlave#175| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#124| state) (|Nic400DefaultSlave#174| state) (|Nic400DefaultSlave#173| state))) ; $flatten\_threads.$procmux$965_Y
(define-fun |Nic400DefaultSlave#176| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#31| state) (|Nic400DefaultSlave#175| state) (|Nic400DefaultSlave#172| state))) ; $flatten\_threads.$0\_t5_state[1:0]
(define-fun |Nic400DefaultSlave#177| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#176| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1462
(define-fun |Nic400DefaultSlave#178| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (ite (|Nic400DefaultSlave#109| state) #b1 #b0) (|Nic400DefaultSlave#16| state))) ; $flatten\_threads.$procmux$971_Y
(define-fun |Nic400DefaultSlave#179| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#101| state) false) (or  (|Nic400DefaultSlave#104| state) false))) ; $flatten\_threads.$logic_and$probes.v:401$566_Y
(define-fun |Nic400DefaultSlave#180| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (|Nic400DefaultSlave#178| state) (ite (|Nic400DefaultSlave#179| state) #b1 #b0))) ; $flatten\_threads.$procmux$974_Y
(define-fun |Nic400DefaultSlave#181| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#101| state) false) (or  (|Nic400DefaultSlave#106| state) false))) ; $flatten\_threads.$logic_and$probes.v:403$568_Y
(define-fun |Nic400DefaultSlave#182| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#181| state) #b0 (|Nic400DefaultSlave#180| state))) ; $flatten\_threads.$procmux$976_Y
(define-fun |Nic400DefaultSlave#183| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1) (|Nic400DefaultSlave#182| state) (|Nic400DefaultSlave#178| state))) ; $flatten\_threads.$0\_t4_state[0:0]
(define-fun |Nic400DefaultSlave#184| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#183| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1460
(define-fun |Nic400DefaultSlave#185| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1) (|Nic400DefaultSlave#14| state) #b0000000000000000)) ; $flatten\_threads.$procmux$921_Y
(define-fun |Nic400DefaultSlave#186| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#14| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1404 [15:0]
(define-fun |Nic400DefaultSlave#187| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#101| state) (|Nic400DefaultSlave#186| state) (|Nic400DefaultSlave#185| state))) ; $flatten\_threads.$procmux$925_Y
(define-fun |Nic400DefaultSlave#188| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#16| state)) #b1) (|Nic400DefaultSlave#187| state) (|Nic400DefaultSlave#185| state))) ; $flatten\_threads.$0\_t4_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#189| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#188| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1468
(define-fun |Nic400DefaultSlave#190| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) #b01 (|Nic400DefaultSlave#12| state))) ; $flatten\_threads.$procmux$980_Y
(define-fun |Nic400DefaultSlave#191| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#85| state) #b10 (|Nic400DefaultSlave#190| state))) ; $flatten\_threads.$procmux$982_Y
(define-fun |Nic400DefaultSlave#192| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) (|Nic400DefaultSlave#191| state) (|Nic400DefaultSlave#190| state))) ; $flatten\_threads.$procmux$984_Y
(define-fun |Nic400DefaultSlave#193| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#29| state) (|Nic400DefaultSlave#192| state) (|Nic400DefaultSlave#12| state))) ; $flatten\_threads.$procmux$986_Y
(define-fun |Nic400DefaultSlave#194| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#85| state) #b10 (|Nic400DefaultSlave#193| state))) ; $flatten\_threads.$procmux$988_Y
(define-fun |Nic400DefaultSlave#195| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#91| state) #b00 (|Nic400DefaultSlave#194| state))) ; $flatten\_threads.$procmux$990_Y
(define-fun |Nic400DefaultSlave#196| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#85| state) (|Nic400DefaultSlave#195| state) (|Nic400DefaultSlave#194| state))) ; $flatten\_threads.$procmux$992_Y
(define-fun |Nic400DefaultSlave#197| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#28| state) (|Nic400DefaultSlave#196| state) (|Nic400DefaultSlave#193| state))) ; $flatten\_threads.$procmux$994_Y
(define-fun |Nic400DefaultSlave#198| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#91| state) #b00 (|Nic400DefaultSlave#197| state))) ; $flatten\_threads.$procmux$996_Y
(define-fun |Nic400DefaultSlave#199| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) #b01 (|Nic400DefaultSlave#198| state))) ; $flatten\_threads.$procmux$998_Y
(define-fun |Nic400DefaultSlave#200| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#91| state) (|Nic400DefaultSlave#199| state) (|Nic400DefaultSlave#198| state))) ; $flatten\_threads.$procmux$1000_Y
(define-fun |Nic400DefaultSlave#201| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#27| state) (|Nic400DefaultSlave#200| state) (|Nic400DefaultSlave#197| state))) ; $flatten\_threads.$0\_t3_state[1:0]
(define-fun |Nic400DefaultSlave#202| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#201| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1482
(define-fun |Nic400DefaultSlave#203| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (ite (|Nic400DefaultSlave#76| state) #b1 #b0) (|Nic400DefaultSlave#10| state))) ; $flatten\_threads.$procmux$1006_Y
(define-fun |Nic400DefaultSlave#204| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#68| state) false) (or  (|Nic400DefaultSlave#71| state) false))) ; $flatten\_threads.$logic_and$probes.v:364$541_Y
(define-fun |Nic400DefaultSlave#205| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (|Nic400DefaultSlave#203| state) (ite (|Nic400DefaultSlave#204| state) #b1 #b0))) ; $flatten\_threads.$procmux$1009_Y
(define-fun |Nic400DefaultSlave#206| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#68| state) false) (or  (|Nic400DefaultSlave#73| state) false))) ; $flatten\_threads.$logic_and$probes.v:366$543_Y
(define-fun |Nic400DefaultSlave#207| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#206| state) #b0 (|Nic400DefaultSlave#205| state))) ; $flatten\_threads.$procmux$1011_Y
(define-fun |Nic400DefaultSlave#208| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1) (|Nic400DefaultSlave#207| state) (|Nic400DefaultSlave#203| state))) ; $flatten\_threads.$0\_t2_state[0:0]
(define-fun |Nic400DefaultSlave#209| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#208| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1470
(define-fun |Nic400DefaultSlave#210| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1) (|Nic400DefaultSlave#8| state) #b0000000000000000)) ; $flatten\_threads.$procmux$929_Y
(define-fun |Nic400DefaultSlave#211| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#8| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1402 [15:0]
(define-fun |Nic400DefaultSlave#212| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#68| state) (|Nic400DefaultSlave#211| state) (|Nic400DefaultSlave#210| state))) ; $flatten\_threads.$procmux$933_Y
(define-fun |Nic400DefaultSlave#213| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1) (|Nic400DefaultSlave#212| state) (|Nic400DefaultSlave#210| state))) ; $flatten\_threads.$0\_t2_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#214| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#213| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1466
(define-fun |Nic400DefaultSlave#215| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#46| state) #b01 (|Nic400DefaultSlave#6| state))) ; $flatten\_threads.$procmux$1015_Y
(define-fun |Nic400DefaultSlave#216| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#52| state) #b10 (|Nic400DefaultSlave#215| state))) ; $flatten\_threads.$procmux$1017_Y
(define-fun |Nic400DefaultSlave#217| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#46| state) (|Nic400DefaultSlave#216| state) (|Nic400DefaultSlave#215| state))) ; $flatten\_threads.$procmux$1019_Y
(define-fun |Nic400DefaultSlave#218| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#25| state) (|Nic400DefaultSlave#217| state) (|Nic400DefaultSlave#6| state))) ; $flatten\_threads.$procmux$1021_Y
(define-fun |Nic400DefaultSlave#219| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#52| state) #b10 (|Nic400DefaultSlave#218| state))) ; $flatten\_threads.$procmux$1023_Y
(define-fun |Nic400DefaultSlave#220| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#58| state) #b00 (|Nic400DefaultSlave#219| state))) ; $flatten\_threads.$procmux$1025_Y
(define-fun |Nic400DefaultSlave#221| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#52| state) (|Nic400DefaultSlave#220| state) (|Nic400DefaultSlave#219| state))) ; $flatten\_threads.$procmux$1027_Y
(define-fun |Nic400DefaultSlave#222| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#24| state) (|Nic400DefaultSlave#221| state) (|Nic400DefaultSlave#218| state))) ; $flatten\_threads.$procmux$1029_Y
(define-fun |Nic400DefaultSlave#223| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#58| state) #b00 (|Nic400DefaultSlave#222| state))) ; $flatten\_threads.$procmux$1031_Y
(define-fun |Nic400DefaultSlave#224| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#46| state) #b01 (|Nic400DefaultSlave#223| state))) ; $flatten\_threads.$procmux$1033_Y
(define-fun |Nic400DefaultSlave#225| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#58| state) (|Nic400DefaultSlave#224| state) (|Nic400DefaultSlave#223| state))) ; $flatten\_threads.$procmux$1035_Y
(define-fun |Nic400DefaultSlave#226| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#23| state) (|Nic400DefaultSlave#225| state) (|Nic400DefaultSlave#222| state))) ; $flatten\_threads.$0\_t1_state[1:0]
(define-fun |Nic400DefaultSlave#227| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#226| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1476
(define-fun |Nic400DefaultSlave#228| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (ite (|Nic400DefaultSlave#43| state) #b1 #b0) (|Nic400DefaultSlave#4| state))) ; $flatten\_threads.$procmux$1041_Y
(define-fun |Nic400DefaultSlave#229| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#35| state) false) (or  (|Nic400DefaultSlave#38| state) false))) ; $flatten\_threads.$logic_and$probes.v:327$516_Y
(define-fun |Nic400DefaultSlave#230| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvor (|Nic400DefaultSlave#228| state) (ite (|Nic400DefaultSlave#229| state) #b1 #b0))) ; $flatten\_threads.$procmux$1044_Y
(define-fun |Nic400DefaultSlave#231| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#35| state) false) (or  (|Nic400DefaultSlave#40| state) false))) ; $flatten\_threads.$logic_and$probes.v:329$518_Y
(define-fun |Nic400DefaultSlave#232| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#231| state) #b0 (|Nic400DefaultSlave#230| state))) ; $flatten\_threads.$procmux$1046_Y
(define-fun |Nic400DefaultSlave#233| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1) (|Nic400DefaultSlave#232| state) (|Nic400DefaultSlave#228| state))) ; $flatten\_threads.$0\_t0_state[0:0]
(define-fun |Nic400DefaultSlave#234| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#233| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1480
(define-fun |Nic400DefaultSlave#235| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1) (|Nic400DefaultSlave#2| state) #b0000000000000000)) ; $flatten\_threads.$procmux$937_Y
(define-fun |Nic400DefaultSlave#236| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#2| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1403 [15:0]
(define-fun |Nic400DefaultSlave#237| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#35| state) (|Nic400DefaultSlave#236| state) (|Nic400DefaultSlave#235| state))) ; $flatten\_threads.$procmux$941_Y
(define-fun |Nic400DefaultSlave#238| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1) (|Nic400DefaultSlave#237| state) (|Nic400DefaultSlave#235| state))) ; $flatten\_threads.$0\_t0_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#239| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#1| state)) #b1) (|Nic400DefaultSlave#238| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1464
(define-fun |Nic400DefaultSlave_a| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_u| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_i| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_h| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_t| ((state |Nic400DefaultSlave_s|) (next_state |Nic400DefaultSlave_s|)) Bool (and
  (= (|Nic400DefaultSlave#158| state) (|Nic400DefaultSlave#21| next_state)) ; $procdff$1230 $auto$async2sync.cc:253:execute$1437
  (= (|Nic400DefaultSlave#161| state) (|Nic400DefaultSlave#20| next_state)) ; $procdff$1215 $auto$async2sync.cc:253:execute$1431
  (= (|Nic400DefaultSlave#164| state) (|Nic400DefaultSlave#19| next_state)) ; $procdff$1200 $auto$async2sync.cc:253:execute$1425
  (= (|Nic400DefaultSlave#177| state) (|Nic400DefaultSlave#17| next_state)) ; $flatten/_threads.$procdff$1265 $auto$async2sync.cc:253:execute$1415
  (= (|Nic400DefaultSlave#184| state) (|Nic400DefaultSlave#15| next_state)) ; $flatten/_threads.$procdff$1260 $auto$async2sync.cc:253:execute$1413
  (= (|Nic400DefaultSlave#189| state) (|Nic400DefaultSlave#13| next_state)) ; $flatten/_threads.$procdff$1280 $auto$async2sync.cc:253:execute$1421
  (= (|Nic400DefaultSlave#202| state) (|Nic400DefaultSlave#11| next_state)) ; $flatten/_threads.$procdff$1255 $auto$async2sync.cc:253:execute$1411
  (= (|Nic400DefaultSlave#209| state) (|Nic400DefaultSlave#9| next_state)) ; $flatten/_threads.$procdff$1250 $auto$async2sync.cc:253:execute$1409
  (= (|Nic400DefaultSlave#214| state) (|Nic400DefaultSlave#7| next_state)) ; $flatten/_threads.$procdff$1275 $auto$async2sync.cc:253:execute$1419
  (= (|Nic400DefaultSlave#227| state) (|Nic400DefaultSlave#5| next_state)) ; $flatten/_threads.$procdff$1245 $auto$async2sync.cc:253:execute$1407
  (= (|Nic400DefaultSlave#234| state) (|Nic400DefaultSlave#3| next_state)) ; $flatten/_threads.$procdff$1240 $auto$async2sync.cc:253:execute$1405
  (= (|Nic400DefaultSlave#239| state) (|Nic400DefaultSlave#0| next_state)) ; $flatten/_threads.$procdff$1270 $auto$async2sync.cc:253:execute$1417
)) ; end of module Nic400DefaultSlave
; yosys-smt2-topmod Nic400DefaultSlave
; end of yosys output
(declare-const s |Nic400DefaultSlave_s|)
(declare-const t |Nic400DefaultSlave_s|)
(assert (|Nic400DefaultSlave_t| s t))
(assert (|Nic400DefaultSlave_n rst| t))
(assert (or
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t0_wait_until_s0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t0_wait_until_s0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b1| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b1| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t2_wait_until_s0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t2_wait_until_s0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b1| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b1| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t4_wait_until_s0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t4_wait_until_s0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b0| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b0| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b1| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b1| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_complete| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_pending| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_pending| t)))
(and (|Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_complete| s) (not (|Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_complete| t)))
))
(check-sat)
