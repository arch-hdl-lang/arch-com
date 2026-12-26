(set-logic QF_BV)
;   _auto_thread_t0_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S0_wait_until && m_0_ar_valid |=> _t0_state == _t0_S1_dispatch)
;   _auto_thread_t0_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S1_dispatch && m_0_r_ready && _t0_loop_cnt_0 < 16'(rd_len[0]) |=> _t0_state == _t0_S1_dispatch)
;   _auto_thread_t0_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t0_state == _t0_S1_dispatch && m_0_r_ready && _t0_loop_cnt_0 >= 16'(rd_len[0]) |=> _t0_state == _t0_S0_wait_until)
;   _auto_thread_t1_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S0_wait_until && m_0_aw_valid && (!b_pending[0] || m_0_b_ready) && !(m_0_w_valid && m_0_w_last) |=> _t1_state == _t1_S1_wait_until)
;   _auto_thread_t1_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S0_wait_until && m_0_aw_valid && (!b_pending[0] || m_0_b_ready) && m_0_w_valid && m_0_w_last |=> _t1_state == _t1_S2_wait_until)
;   _auto_thread_t1_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S1_wait_until && m_0_w_valid && m_0_w_last && !m_0_b_ready |=> _t1_state == _t1_S2_wait_until)
;   _auto_thread_t1_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S1_wait_until && m_0_w_valid && m_0_w_last && m_0_b_ready |=> _t1_state == _t1_S0_wait_until)
;   _auto_thread_t1_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S2_wait_until && m_0_b_ready && !(m_0_aw_valid && (!b_pending[0] || m_0_b_ready)) |=> _t1_state == _t1_S0_wait_until)
;   _auto_thread_t1_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t1_state == _t1_S2_wait_until && m_0_b_ready && m_0_aw_valid && (!b_pending[0] || m_0_b_ready) |=> _t1_state == _t1_S1_wait_until)
;   _auto_thread_t2_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S0_wait_until && m_1_ar_valid |=> _t2_state == _t2_S1_dispatch)
;   _auto_thread_t2_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S1_dispatch && m_1_r_ready && _t2_loop_cnt_0 < 16'(rd_len[1]) |=> _t2_state == _t2_S1_dispatch)
;   _auto_thread_t2_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t2_state == _t2_S1_dispatch && m_1_r_ready && _t2_loop_cnt_0 >= 16'(rd_len[1]) |=> _t2_state == _t2_S0_wait_until)
;   _auto_thread_t3_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S0_wait_until && m_1_aw_valid && (!b_pending[1] || m_1_b_ready) && !(m_1_w_valid && m_1_w_last) |=> _t3_state == _t3_S1_wait_until)
;   _auto_thread_t3_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S0_wait_until && m_1_aw_valid && (!b_pending[1] || m_1_b_ready) && m_1_w_valid && m_1_w_last |=> _t3_state == _t3_S2_wait_until)
;   _auto_thread_t3_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S1_wait_until && m_1_w_valid && m_1_w_last && !m_1_b_ready |=> _t3_state == _t3_S2_wait_until)
;   _auto_thread_t3_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S1_wait_until && m_1_w_valid && m_1_w_last && m_1_b_ready |=> _t3_state == _t3_S0_wait_until)
;   _auto_thread_t3_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S2_wait_until && m_1_b_ready && !(m_1_aw_valid && (!b_pending[1] || m_1_b_ready)) |=> _t3_state == _t3_S0_wait_until)
;   _auto_thread_t3_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t3_state == _t3_S2_wait_until && m_1_b_ready && m_1_aw_valid && (!b_pending[1] || m_1_b_ready) |=> _t3_state == _t3_S1_wait_until)
;   _auto_thread_t4_wait_until_s0: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S0_wait_until && m_2_ar_valid |=> _t4_state == _t4_S1_dispatch)
;   _auto_thread_t4_branch_s1_b0: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S1_dispatch && m_2_r_ready && _t4_loop_cnt_0 < 16'(rd_len[2]) |=> _t4_state == _t4_S1_dispatch)
;   _auto_thread_t4_branch_s1_b1: assert property (@(posedge clk) disable iff (!rst) rst && _t4_state == _t4_S1_dispatch && m_2_r_ready && _t4_loop_cnt_0 >= 16'(rd_len[2]) |=> _t4_state == _t4_S0_wait_until)
;   _auto_thread_t5_wait_until_s0_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S0_wait_until && m_2_aw_valid && (!b_pending[2] || m_2_b_ready) && !(m_2_w_valid && m_2_w_last) |=> _t5_state == _t5_S1_wait_until)
;   _auto_thread_t5_wait_until_s0_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S0_wait_until && m_2_aw_valid && (!b_pending[2] || m_2_b_ready) && m_2_w_valid && m_2_w_last |=> _t5_state == _t5_S2_wait_until)
;   _auto_thread_t5_wait_until_s1_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S1_wait_until && m_2_w_valid && m_2_w_last && !m_2_b_ready |=> _t5_state == _t5_S2_wait_until)
;   _auto_thread_t5_wait_until_s1_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S1_wait_until && m_2_w_valid && m_2_w_last && m_2_b_ready |=> _t5_state == _t5_S0_wait_until)
;   _auto_thread_t5_wait_until_s2_pending: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S2_wait_until && m_2_b_ready && !(m_2_aw_valid && (!b_pending[2] || m_2_b_ready)) |=> _t5_state == _t5_S0_wait_until)
;   _auto_thread_t5_wait_until_s2_complete: assert property (@(posedge clk) disable iff (!rst) rst && _t5_state == _t5_S2_wait_until && m_2_b_ready && m_2_aw_valid && (!b_pending[2] || m_2_b_ready) |=> _t5_state == _t5_S1_wait_until)
; SMT-LIBv2 description generated by Yosys 0.67+post (git sha1 b8e7da6f40ae8f552c116bf6c359b07c6533e159, Release, AppleClang clang++ 21.0.0.21000099)
; yosys-smt2-stbv
; yosys-smt2-module Nic400DefaultSlave
(define-sort |Nic400DefaultSlave_s| () (_ BitVec 609))
(define-fun |Nic400DefaultSlave_is| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) state) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1613"], "smtname": 0, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 2 1) state)) ; $auto$async2sync.cc:253:execute$1613
; yosys-smt2-register $auto$async2sync.cc:253:execute$1613 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1613| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#0| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1615"], "smtname": 1, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#1| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 18 3) state)) ; $auto$async2sync.cc:253:execute$1615
; yosys-smt2-register $auto$async2sync.cc:253:execute$1615 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1615| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#1| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1617"], "smtname": 2, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#2| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 34 19) state)) ; $auto$async2sync.cc:253:execute$1617
; yosys-smt2-register $auto$async2sync.cc:253:execute$1617 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1617| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#2| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1619"], "smtname": 3, "smtoffset": 0, "type": "reg", "width": 16}
(define-fun |Nic400DefaultSlave#3| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) ((_ extract 50 35) state)) ; $auto$async2sync.cc:253:execute$1619
; yosys-smt2-register $auto$async2sync.cc:253:execute$1619 16
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1619| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#3| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1621"], "smtname": 4, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#4| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 51 51) state)) ; $auto$async2sync.cc:253:execute$1621
; yosys-smt2-register $auto$async2sync.cc:253:execute$1621 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1621| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#4| state)) #b1))
(define-fun |Nic400DefaultSlave#5| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 52 52) state)) ; \rst
(define-fun |Nic400DefaultSlave#6| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#1| state) #b0000000000000000)) ; \_threads._t0_loop_cnt_0
; yosys-smt2-wire _threads._t0_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t0_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#6| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1603"], "smtname": 7, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#7| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 53 53) state)) ; $auto$async2sync.cc:253:execute$1603
(define-fun |Nic400DefaultSlave#8| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#7| state) #b0)) ; \_threads._t0_state
; yosys-smt2-wire _threads._t0_state 1
(define-fun |Nic400DefaultSlave_n _threads._t0_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1605"], "smtname": 9, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#9| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 55 54) state)) ; $auto$async2sync.cc:253:execute$1605
(define-fun |Nic400DefaultSlave#10| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#9| state) #b00)) ; \_threads._t1_state
; yosys-smt2-wire _threads._t1_state 2
(define-fun |Nic400DefaultSlave_n _threads._t1_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#10| state))
(define-fun |Nic400DefaultSlave#11| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#2| state) #b0000000000000000)) ; \_threads._t2_loop_cnt_0
; yosys-smt2-wire _threads._t2_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t2_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#11| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1607"], "smtname": 12, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#12| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 56 56) state)) ; $auto$async2sync.cc:253:execute$1607
(define-fun |Nic400DefaultSlave#13| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#12| state) #b0)) ; \_threads._t2_state
; yosys-smt2-wire _threads._t2_state 1
(define-fun |Nic400DefaultSlave_n _threads._t2_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1609"], "smtname": 14, "smtoffset": 0, "type": "reg", "width": 2}
(define-fun |Nic400DefaultSlave#14| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) ((_ extract 58 57) state)) ; $auto$async2sync.cc:253:execute$1609
(define-fun |Nic400DefaultSlave#15| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#14| state) #b00)) ; \_threads._t3_state
; yosys-smt2-wire _threads._t3_state 2
(define-fun |Nic400DefaultSlave_n _threads._t3_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#15| state))
(define-fun |Nic400DefaultSlave#16| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#3| state) #b0000000000000000)) ; \_threads._t4_loop_cnt_0
; yosys-smt2-wire _threads._t4_loop_cnt_0 16
(define-fun |Nic400DefaultSlave_n _threads._t4_loop_cnt_0| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (|Nic400DefaultSlave#16| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1611"], "smtname": 17, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#17| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 59 59) state)) ; $auto$async2sync.cc:253:execute$1611
(define-fun |Nic400DefaultSlave#18| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#17| state) #b0)) ; \_threads._t4_state
; yosys-smt2-wire _threads._t4_state 1
(define-fun |Nic400DefaultSlave_n _threads._t4_state| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1))
(define-fun |Nic400DefaultSlave#19| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#0| state) #b00)) ; \_threads._t5_state
; yosys-smt2-wire _threads._t5_state 2
(define-fun |Nic400DefaultSlave_n _threads._t5_state| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#19| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1625"], "smtname": 20, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#20| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 67 60) state)) ; $auto$async2sync.cc:253:execute$1625
; yosys-smt2-register $auto$async2sync.cc:253:execute$1625 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1625| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#20| state))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1637"], "smtname": 21, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#21| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 68 68) state)) ; $auto$async2sync.cc:253:execute$1637
(define-fun |Nic400DefaultSlave#22| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#21| state) #b0)) ; \_threads.m_0_b_valid
; yosys-smt2-wire _threads.m_0_b_valid 1
(define-fun |Nic400DefaultSlave_n _threads.m_0_b_valid| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1629"], "smtname": 23, "smtoffset": 0, "type": "reg", "width": 1}
(define-fun |Nic400DefaultSlave#23| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) ((_ extract 69 69) state)) ; $auto$async2sync.cc:253:execute$1629
; yosys-smt2-register $auto$async2sync.cc:253:execute$1629 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1629| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#23| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1633"], "smtname": 24, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#24| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 77 70) state)) ; $auto$async2sync.cc:253:execute$1633
; yosys-smt2-register $auto$async2sync.cc:253:execute$1633 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1633| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#24| state))
(define-fun |Nic400DefaultSlave#25| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#10| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#10| state)) #b1)))) ; \_threads.post_auto_thread_t1_wait_until_s1_complete
(define-fun |Nic400DefaultSlave#26| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 78 78) state) #b1)) ; \m_aw_valid [0]
(define-fun |Nic400DefaultSlave#27| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#25| state) false) (or  (|Nic400DefaultSlave#26| state) false))) ; $flatten\_threads.$logic_and$probes.v:229$511_Y
(define-fun |Nic400DefaultSlave#28| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1) false))) ; $flatten\_threads.$logic_not$probes.v:228$508_Y
(define-fun |Nic400DefaultSlave#29| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 79 79) state) #b1)) ; \m_b_ready [0]
(define-fun |Nic400DefaultSlave#30| ((state |Nic400DefaultSlave_s|)) Bool (or  (|Nic400DefaultSlave#28| state) false  (|Nic400DefaultSlave#29| state) false)) ; $flatten\_threads.$logic_or$probes.v:228$509_Y
(define-fun |Nic400DefaultSlave#31| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#27| state) false) (or  (|Nic400DefaultSlave#30| state) false))) ; $flatten\_threads.$1\m_0_w_ready[0:0]
(define-fun |Nic400DefaultSlave#32| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#10| state) #b01)) ; \_threads.post_auto_thread_t1_wait_until_s0_pending
(define-fun |Nic400DefaultSlave#33| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#32| state) #b1 (ite (|Nic400DefaultSlave#31| state) #b1 #b0))) ; \_threads.m_0_w_ready
; yosys-smt2-wire _threads.m_0_w_ready 1
(define-fun |Nic400DefaultSlave_n _threads.m_0_w_ready| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#33| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1637 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1637| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#21| state)) #b1))
(define-fun |Nic400DefaultSlave#34| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#23| state) #b0)) ; \_threads.m_1_b_valid
; yosys-smt2-wire _threads.m_1_b_valid 1
(define-fun |Nic400DefaultSlave_n _threads.m_1_b_valid| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#34| state)) #b1))
; yosys-smt2-witness {"offset": 0, "path": ["$auto$async2sync.cc:253:execute$1641"], "smtname": 35, "smtoffset": 0, "type": "reg", "width": 8}
(define-fun |Nic400DefaultSlave#35| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) ((_ extract 87 80) state)) ; $auto$async2sync.cc:253:execute$1641
; yosys-smt2-register $auto$async2sync.cc:253:execute$1641 8
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1641| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (|Nic400DefaultSlave#35| state))
(define-fun |Nic400DefaultSlave#36| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#15| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#15| state)) #b1)))) ; \_threads.post_auto_thread_t3_wait_until_s1_complete
(define-fun |Nic400DefaultSlave#37| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 88 88) state) #b1)) ; \m_aw_valid [1]
(define-fun |Nic400DefaultSlave#38| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#36| state) false) (or  (|Nic400DefaultSlave#37| state) false))) ; $flatten\_threads.$logic_and$probes.v:256$531_Y
(define-fun |Nic400DefaultSlave#39| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#34| state)) #b1) false))) ; $flatten\_threads.$logic_not$probes.v:255$528_Y
(define-fun |Nic400DefaultSlave#40| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 89 89) state) #b1)) ; \m_b_ready [1]
(define-fun |Nic400DefaultSlave#41| ((state |Nic400DefaultSlave_s|)) Bool (or  (|Nic400DefaultSlave#39| state) false  (|Nic400DefaultSlave#40| state) false)) ; $flatten\_threads.$logic_or$probes.v:255$529_Y
(define-fun |Nic400DefaultSlave#42| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#38| state) false) (or  (|Nic400DefaultSlave#41| state) false))) ; $flatten\_threads.$1\m_1_w_ready[0:0]
(define-fun |Nic400DefaultSlave#43| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#15| state) #b01)) ; \_threads.post_auto_thread_t3_wait_until_s0_pending
(define-fun |Nic400DefaultSlave#44| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#43| state) #b1 (ite (|Nic400DefaultSlave#42| state) #b1 #b0))) ; \_threads.m_1_w_ready
; yosys-smt2-wire _threads.m_1_w_ready 1
(define-fun |Nic400DefaultSlave_n _threads.m_1_w_ready| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#44| state)) #b1))
(define-fun |Nic400DefaultSlave#45| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#4| state) #b0)) ; \_threads.m_2_b_valid
; yosys-smt2-wire _threads.m_2_b_valid 1
(define-fun |Nic400DefaultSlave_n _threads.m_2_b_valid| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#45| state)) #b1))
(define-fun |Nic400DefaultSlave#46| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#19| state)) #b1) (= ((_ extract 1 1) (|Nic400DefaultSlave#19| state)) #b1)))) ; \_threads.post_auto_thread_t5_wait_until_s1_complete
(define-fun |Nic400DefaultSlave#47| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 90 90) state) #b1)) ; \m_aw_valid [2]
(define-fun |Nic400DefaultSlave#48| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#46| state) false) (or  (|Nic400DefaultSlave#47| state) false))) ; $flatten\_threads.$logic_and$probes.v:283$551_Y
(define-fun |Nic400DefaultSlave#49| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#45| state)) #b1) false))) ; $flatten\_threads.$logic_not$probes.v:282$548_Y
(define-fun |Nic400DefaultSlave#50| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 91 91) state) #b1)) ; \m_b_ready [2]
(define-fun |Nic400DefaultSlave#51| ((state |Nic400DefaultSlave_s|)) Bool (or  (|Nic400DefaultSlave#49| state) false  (|Nic400DefaultSlave#50| state) false)) ; $flatten\_threads.$logic_or$probes.v:282$549_Y
(define-fun |Nic400DefaultSlave#52| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#48| state) false) (or  (|Nic400DefaultSlave#51| state) false))) ; $flatten\_threads.$1\m_2_w_ready[0:0]
(define-fun |Nic400DefaultSlave#53| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#19| state) #b01)) ; \_threads.post_auto_thread_t5_wait_until_s0_pending
(define-fun |Nic400DefaultSlave#54| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#53| state) #b1 (ite (|Nic400DefaultSlave#52| state) #b1 #b0))) ; \_threads.m_2_w_ready
; yosys-smt2-wire _threads.m_2_w_ready 1
(define-fun |Nic400DefaultSlave_n _threads.m_2_w_ready| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#54| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t0_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1))
(define-fun |Nic400DefaultSlave#55| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#8| state))) ; \_threads.post_auto_thread_t0_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t0_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#55| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t0_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t0_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1))
(define-fun |Nic400DefaultSlave#56| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#10| state) #b10)) ; \_threads.post_auto_thread_t1_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#56| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#32| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#25| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#56| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#32| state))
; yosys-smt2-wire _threads.post_auto_thread_t1_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t1_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#25| state))
; yosys-smt2-wire _threads.post_auto_thread_t2_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1))
(define-fun |Nic400DefaultSlave#57| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#13| state))) ; \_threads.post_auto_thread_t2_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t2_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#57| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t2_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t2_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1))
(define-fun |Nic400DefaultSlave#58| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#15| state) #b10)) ; \_threads.post_auto_thread_t3_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#58| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#43| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#36| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#58| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#43| state))
; yosys-smt2-wire _threads.post_auto_thread_t3_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t3_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#36| state))
; yosys-smt2-wire _threads.post_auto_thread_t4_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1))
(define-fun |Nic400DefaultSlave#59| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (bvnot (|Nic400DefaultSlave#18| state))) ; \_threads.post_auto_thread_t4_branch_s1_b1
; yosys-smt2-wire _threads.post_auto_thread_t4_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#59| state)) #b1))
; yosys-smt2-wire _threads.post_auto_thread_t4_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t4_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1))
(define-fun |Nic400DefaultSlave#60| ((state |Nic400DefaultSlave_s|)) Bool (= (|Nic400DefaultSlave#19| state) #b10)) ; \_threads.post_auto_thread_t5_wait_until_s0_complete
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#60| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#53| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#46| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#60| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#53| state))
; yosys-smt2-wire _threads.post_auto_thread_t5_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.post_auto_thread_t5_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#46| state))
(define-fun |Nic400DefaultSlave#61| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:435$721_Y
(define-fun |Nic400DefaultSlave#62| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 92 92) state) #b1)) ; \m_r_ready [0]
(define-fun |Nic400DefaultSlave#63| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#61| state) false) (or  (|Nic400DefaultSlave#62| state) false))) ; $flatten\_threads.$logic_and$probes.v:435$722_Y
(define-fun |Nic400DefaultSlave#64| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#35| state) #b00000000)) ; \_threads.rd_len [7:0]
(define-fun |Nic400DefaultSlave#65| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#6| state) (concat #b00000000 (|Nic400DefaultSlave#64| state)))) ; $flatten\_threads.$lt$probes.v:329$629_Y
(define-fun |Nic400DefaultSlave#66| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#63| state) false) (or  (|Nic400DefaultSlave#65| state) false))) ; \_threads.pre_auto_thread_t0_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t0_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#66| state))
(define-fun |Nic400DefaultSlave#67| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#6| state) (concat #b00000000 (|Nic400DefaultSlave#64| state)))) ; $flatten\_threads.$ge$probes.v:331$631_Y
(define-fun |Nic400DefaultSlave#68| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#63| state) false) (or  (|Nic400DefaultSlave#67| state) false))) ; \_threads.pre_auto_thread_t0_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t0_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#68| state))
(define-fun |Nic400DefaultSlave#69| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#55| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:433$717_Y
(define-fun |Nic400DefaultSlave#70| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 93 93) state) #b1)) ; \m_ar_valid [0]
(define-fun |Nic400DefaultSlave#71| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#69| state) false) (or  (|Nic400DefaultSlave#70| state) false))) ; \_threads.pre_auto_thread_t0_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t0_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t0_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#71| state))
(define-fun |Nic400DefaultSlave#72| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#25| state) false))) ; $flatten\_threads.$logic_and$probes.v:439$733_Y
(define-fun |Nic400DefaultSlave#73| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#72| state) false) (or  (|Nic400DefaultSlave#26| state) false))) ; $flatten\_threads.$logic_and$probes.v:439$734_Y
(define-fun |Nic400DefaultSlave#74| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#73| state) false) (or  (|Nic400DefaultSlave#30| state) false))) ; $flatten\_threads.$logic_and$probes.v:439$737_Y
(define-fun |Nic400DefaultSlave#75| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 94 94) state) #b1)) ; \m_w_valid [0]
(define-fun |Nic400DefaultSlave#76| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#74| state) false) (or  (|Nic400DefaultSlave#75| state) false))) ; $flatten\_threads.$logic_and$probes.v:441$748_Y
(define-fun |Nic400DefaultSlave#77| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 95 95) state) #b1)) ; \m_w_last [0]
(define-fun |Nic400DefaultSlave#78| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#76| state) false) (or  (|Nic400DefaultSlave#77| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#78| state))
(define-fun |Nic400DefaultSlave#79| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#75| state) false) (or  (|Nic400DefaultSlave#77| state) false))) ; $flatten\_threads.$logic_and$probes.v:338$640_Y
(define-fun |Nic400DefaultSlave#80| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#79| state) false))) ; $flatten\_threads.$logic_not$probes.v:439$739_Y
(define-fun |Nic400DefaultSlave#81| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#74| state) false) (or  (|Nic400DefaultSlave#80| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#81| state))
(define-fun |Nic400DefaultSlave#82| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#32| state) false))) ; $flatten\_threads.$logic_and$probes.v:443$752_Y
(define-fun |Nic400DefaultSlave#83| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#82| state) false) (or  (|Nic400DefaultSlave#75| state) false))) ; $flatten\_threads.$logic_and$probes.v:443$753_Y
(define-fun |Nic400DefaultSlave#84| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#83| state) false) (or  (|Nic400DefaultSlave#77| state) false))) ; $flatten\_threads.$logic_and$probes.v:443$754_Y
(define-fun |Nic400DefaultSlave#85| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#84| state) false) (or  (|Nic400DefaultSlave#29| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#85| state))
(define-fun |Nic400DefaultSlave#86| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#29| state) false))) ; $flatten\_threads.$logic_not$probes.v:443$755_Y
(define-fun |Nic400DefaultSlave#87| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#84| state) false) (or  (|Nic400DefaultSlave#86| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#87| state))
(define-fun |Nic400DefaultSlave#88| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#56| state) false))) ; $flatten\_threads.$logic_and$probes.v:447$765_Y
(define-fun |Nic400DefaultSlave#89| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#88| state) false) (or  (|Nic400DefaultSlave#29| state) false))) ; $flatten\_threads.$logic_and$probes.v:447$766_Y
(define-fun |Nic400DefaultSlave#90| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#89| state) false) (or  (|Nic400DefaultSlave#26| state) false))) ; $flatten\_threads.$logic_and$probes.v:449$776_Y
(define-fun |Nic400DefaultSlave#91| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#90| state) false) (or  (|Nic400DefaultSlave#30| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#91| state))
(define-fun |Nic400DefaultSlave#92| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#26| state) false) (or  (|Nic400DefaultSlave#30| state) false))) ; $flatten\_threads.$logic_and$probes.v:335$636_Y
(define-fun |Nic400DefaultSlave#93| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#92| state) false))) ; $flatten\_threads.$logic_not$probes.v:447$770_Y
(define-fun |Nic400DefaultSlave#94| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#89| state) false) (or  (|Nic400DefaultSlave#93| state) false))) ; \_threads.pre_auto_thread_t1_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t1_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t1_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#94| state))
(define-fun |Nic400DefaultSlave#95| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:453$786_Y
(define-fun |Nic400DefaultSlave#96| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 96 96) state) #b1)) ; \m_r_ready [1]
(define-fun |Nic400DefaultSlave#97| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#95| state) false) (or  (|Nic400DefaultSlave#96| state) false))) ; $flatten\_threads.$logic_and$probes.v:453$787_Y
(define-fun |Nic400DefaultSlave#98| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#24| state) #b00000000)) ; \_threads.rd_len [15:8]
(define-fun |Nic400DefaultSlave#99| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#11| state) (concat #b00000000 (|Nic400DefaultSlave#98| state)))) ; $flatten\_threads.$lt$probes.v:366$663_Y
(define-fun |Nic400DefaultSlave#100| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#97| state) false) (or  (|Nic400DefaultSlave#99| state) false))) ; \_threads.pre_auto_thread_t2_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t2_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#100| state))
(define-fun |Nic400DefaultSlave#101| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#11| state) (concat #b00000000 (|Nic400DefaultSlave#98| state)))) ; $flatten\_threads.$ge$probes.v:368$665_Y
(define-fun |Nic400DefaultSlave#102| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#97| state) false) (or  (|Nic400DefaultSlave#101| state) false))) ; \_threads.pre_auto_thread_t2_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t2_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#102| state))
(define-fun |Nic400DefaultSlave#103| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#57| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:451$782_Y
(define-fun |Nic400DefaultSlave#104| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 97 97) state) #b1)) ; \m_ar_valid [1]
(define-fun |Nic400DefaultSlave#105| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#103| state) false) (or  (|Nic400DefaultSlave#104| state) false))) ; \_threads.pre_auto_thread_t2_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t2_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t2_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#105| state))
(define-fun |Nic400DefaultSlave#106| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#36| state) false))) ; $flatten\_threads.$logic_and$probes.v:457$798_Y
(define-fun |Nic400DefaultSlave#107| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#106| state) false) (or  (|Nic400DefaultSlave#37| state) false))) ; $flatten\_threads.$logic_and$probes.v:457$799_Y
(define-fun |Nic400DefaultSlave#108| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#107| state) false) (or  (|Nic400DefaultSlave#41| state) false))) ; $flatten\_threads.$logic_and$probes.v:457$802_Y
(define-fun |Nic400DefaultSlave#109| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 98 98) state) #b1)) ; \m_w_valid [1]
(define-fun |Nic400DefaultSlave#110| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#108| state) false) (or  (|Nic400DefaultSlave#109| state) false))) ; $flatten\_threads.$logic_and$probes.v:459$813_Y
(define-fun |Nic400DefaultSlave#111| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 99 99) state) #b1)) ; \m_w_last [1]
(define-fun |Nic400DefaultSlave#112| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#110| state) false) (or  (|Nic400DefaultSlave#111| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#112| state))
(define-fun |Nic400DefaultSlave#113| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#109| state) false) (or  (|Nic400DefaultSlave#111| state) false))) ; $flatten\_threads.$logic_and$probes.v:375$674_Y
(define-fun |Nic400DefaultSlave#114| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#113| state) false))) ; $flatten\_threads.$logic_not$probes.v:457$804_Y
(define-fun |Nic400DefaultSlave#115| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#108| state) false) (or  (|Nic400DefaultSlave#114| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#115| state))
(define-fun |Nic400DefaultSlave#116| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#43| state) false))) ; $flatten\_threads.$logic_and$probes.v:461$817_Y
(define-fun |Nic400DefaultSlave#117| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#116| state) false) (or  (|Nic400DefaultSlave#109| state) false))) ; $flatten\_threads.$logic_and$probes.v:461$818_Y
(define-fun |Nic400DefaultSlave#118| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#117| state) false) (or  (|Nic400DefaultSlave#111| state) false))) ; $flatten\_threads.$logic_and$probes.v:461$819_Y
(define-fun |Nic400DefaultSlave#119| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#118| state) false) (or  (|Nic400DefaultSlave#40| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#119| state))
(define-fun |Nic400DefaultSlave#120| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#40| state) false))) ; $flatten\_threads.$logic_not$probes.v:461$820_Y
(define-fun |Nic400DefaultSlave#121| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#118| state) false) (or  (|Nic400DefaultSlave#120| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#121| state))
(define-fun |Nic400DefaultSlave#122| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#58| state) false))) ; $flatten\_threads.$logic_and$probes.v:465$830_Y
(define-fun |Nic400DefaultSlave#123| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#122| state) false) (or  (|Nic400DefaultSlave#40| state) false))) ; $flatten\_threads.$logic_and$probes.v:465$831_Y
(define-fun |Nic400DefaultSlave#124| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#123| state) false) (or  (|Nic400DefaultSlave#37| state) false))) ; $flatten\_threads.$logic_and$probes.v:467$841_Y
(define-fun |Nic400DefaultSlave#125| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#124| state) false) (or  (|Nic400DefaultSlave#41| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#125| state))
(define-fun |Nic400DefaultSlave#126| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#37| state) false) (or  (|Nic400DefaultSlave#41| state) false))) ; $flatten\_threads.$logic_and$probes.v:372$670_Y
(define-fun |Nic400DefaultSlave#127| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#126| state) false))) ; $flatten\_threads.$logic_not$probes.v:465$835_Y
(define-fun |Nic400DefaultSlave#128| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#123| state) false) (or  (|Nic400DefaultSlave#127| state) false))) ; \_threads.pre_auto_thread_t3_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t3_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t3_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#128| state))
(define-fun |Nic400DefaultSlave#129| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:471$851_Y
(define-fun |Nic400DefaultSlave#130| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 100 100) state) #b1)) ; \m_r_ready [2]
(define-fun |Nic400DefaultSlave#131| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#129| state) false) (or  (|Nic400DefaultSlave#130| state) false))) ; $flatten\_threads.$logic_and$probes.v:471$852_Y
(define-fun |Nic400DefaultSlave#132| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#20| state) #b00000000)) ; \_threads.rd_len [23:16]
(define-fun |Nic400DefaultSlave#133| ((state |Nic400DefaultSlave_s|)) Bool (bvult (|Nic400DefaultSlave#16| state) (concat #b00000000 (|Nic400DefaultSlave#132| state)))) ; $flatten\_threads.$lt$probes.v:403$697_Y
(define-fun |Nic400DefaultSlave#134| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#131| state) false) (or  (|Nic400DefaultSlave#133| state) false))) ; \_threads.pre_auto_thread_t4_branch_s1_b0
; yosys-smt2-wire _threads.pre_auto_thread_t4_branch_s1_b0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#134| state))
(define-fun |Nic400DefaultSlave#135| ((state |Nic400DefaultSlave_s|)) Bool (bvuge (|Nic400DefaultSlave#16| state) (concat #b00000000 (|Nic400DefaultSlave#132| state)))) ; $flatten\_threads.$ge$probes.v:405$699_Y
(define-fun |Nic400DefaultSlave#136| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#131| state) false) (or  (|Nic400DefaultSlave#135| state) false))) ; \_threads.pre_auto_thread_t4_branch_s1_b1
; yosys-smt2-wire _threads.pre_auto_thread_t4_branch_s1_b1 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_branch_s1_b1| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#136| state))
(define-fun |Nic400DefaultSlave#137| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#59| state)) #b1) false))) ; $flatten\_threads.$logic_and$probes.v:469$847_Y
(define-fun |Nic400DefaultSlave#138| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 101 101) state) #b1)) ; \m_ar_valid [2]
(define-fun |Nic400DefaultSlave#139| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#137| state) false) (or  (|Nic400DefaultSlave#138| state) false))) ; \_threads.pre_auto_thread_t4_wait_until_s0
; yosys-smt2-wire _threads.pre_auto_thread_t4_wait_until_s0 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t4_wait_until_s0| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#139| state))
(define-fun |Nic400DefaultSlave#140| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#46| state) false))) ; $flatten\_threads.$logic_and$probes.v:475$863_Y
(define-fun |Nic400DefaultSlave#141| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#140| state) false) (or  (|Nic400DefaultSlave#47| state) false))) ; $flatten\_threads.$logic_and$probes.v:475$864_Y
(define-fun |Nic400DefaultSlave#142| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#141| state) false) (or  (|Nic400DefaultSlave#51| state) false))) ; $flatten\_threads.$logic_and$probes.v:475$867_Y
(define-fun |Nic400DefaultSlave#143| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 102 102) state) #b1)) ; \m_w_valid [2]
(define-fun |Nic400DefaultSlave#144| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#142| state) false) (or  (|Nic400DefaultSlave#143| state) false))) ; $flatten\_threads.$logic_and$probes.v:477$878_Y
(define-fun |Nic400DefaultSlave#145| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 103 103) state) #b1)) ; \m_w_last [2]
(define-fun |Nic400DefaultSlave#146| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#144| state) false) (or  (|Nic400DefaultSlave#145| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s0_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s0_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#146| state))
(define-fun |Nic400DefaultSlave#147| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#143| state) false) (or  (|Nic400DefaultSlave#145| state) false))) ; $flatten\_threads.$logic_and$probes.v:412$708_Y
(define-fun |Nic400DefaultSlave#148| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#147| state) false))) ; $flatten\_threads.$logic_not$probes.v:475$869_Y
(define-fun |Nic400DefaultSlave#149| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#142| state) false) (or  (|Nic400DefaultSlave#148| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s0_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s0_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s0_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#149| state))
(define-fun |Nic400DefaultSlave#150| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#53| state) false))) ; $flatten\_threads.$logic_and$probes.v:479$882_Y
(define-fun |Nic400DefaultSlave#151| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#150| state) false) (or  (|Nic400DefaultSlave#143| state) false))) ; $flatten\_threads.$logic_and$probes.v:479$883_Y
(define-fun |Nic400DefaultSlave#152| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#151| state) false) (or  (|Nic400DefaultSlave#145| state) false))) ; $flatten\_threads.$logic_and$probes.v:479$884_Y
(define-fun |Nic400DefaultSlave#153| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#152| state) false) (or  (|Nic400DefaultSlave#50| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s1_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s1_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#153| state))
(define-fun |Nic400DefaultSlave#154| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#50| state) false))) ; $flatten\_threads.$logic_not$probes.v:479$885_Y
(define-fun |Nic400DefaultSlave#155| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#152| state) false) (or  (|Nic400DefaultSlave#154| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s1_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s1_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s1_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#155| state))
(define-fun |Nic400DefaultSlave#156| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) false) (or  (|Nic400DefaultSlave#60| state) false))) ; $flatten\_threads.$logic_and$probes.v:483$895_Y
(define-fun |Nic400DefaultSlave#157| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#156| state) false) (or  (|Nic400DefaultSlave#50| state) false))) ; $flatten\_threads.$logic_and$probes.v:483$896_Y
(define-fun |Nic400DefaultSlave#158| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#157| state) false) (or  (|Nic400DefaultSlave#47| state) false))) ; $flatten\_threads.$logic_and$probes.v:485$906_Y
(define-fun |Nic400DefaultSlave#159| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#158| state) false) (or  (|Nic400DefaultSlave#51| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s2_complete
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s2_complete 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_complete| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#159| state))
(define-fun |Nic400DefaultSlave#160| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#47| state) false) (or  (|Nic400DefaultSlave#51| state) false))) ; $flatten\_threads.$logic_and$probes.v:409$704_Y
(define-fun |Nic400DefaultSlave#161| ((state |Nic400DefaultSlave_s|)) Bool (not (or  (|Nic400DefaultSlave#160| state) false))) ; $flatten\_threads.$logic_not$probes.v:483$900_Y
(define-fun |Nic400DefaultSlave#162| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#157| state) false) (or  (|Nic400DefaultSlave#161| state) false))) ; \_threads.pre_auto_thread_t5_wait_until_s2_pending
; yosys-smt2-wire _threads.pre_auto_thread_t5_wait_until_s2_pending 1
(define-fun |Nic400DefaultSlave_n _threads.pre_auto_thread_t5_wait_until_s2_pending| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#162| state))
; yosys-smt2-wire _threads.rd_len 24
(define-fun |Nic400DefaultSlave_n _threads.rd_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (concat (|Nic400DefaultSlave#132| state) (concat (|Nic400DefaultSlave#98| state) (|Nic400DefaultSlave#64| state))))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1611 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1611| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#17| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1609 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1609| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#14| state))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1607 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1607| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#12| state)) #b1))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1605 2
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1605| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (|Nic400DefaultSlave#9| state))
(define-fun |Nic400DefaultSlave#163| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 104 104) state) #b1)) ; \clk
; yosys-smt2-input clk 1
; yosys-smt2-wire clk 1
; yosys-smt2-clock clk posedge
; yosys-smt2-witness {"offset": 0, "path": ["\\clk"], "smtname": "clk", "smtoffset": 0, "type": "posedge", "width": 1}
; yosys-smt2-witness {"offset": 0, "path": ["\\clk"], "smtname": "clk", "smtoffset": 0, "type": "input", "width": 1}
(define-fun |Nic400DefaultSlave_n clk| ((state |Nic400DefaultSlave_s|)) Bool (|Nic400DefaultSlave#163| state))
(define-fun |Nic400DefaultSlave#164| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 200 105) state)) ; \m_ar_addr
; yosys-smt2-input m_ar_addr 96
; yosys-smt2-wire m_ar_addr 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_addr"], "smtname": "m_ar_addr", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_ar_addr| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#164| state))
(define-fun |Nic400DefaultSlave#165| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) ((_ extract 206 201) state)) ; \m_ar_burst
; yosys-smt2-input m_ar_burst 6
; yosys-smt2-wire m_ar_burst 6
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_burst"], "smtname": "m_ar_burst", "smtoffset": 0, "type": "input", "width": 6}
(define-fun |Nic400DefaultSlave_n m_ar_burst| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) (|Nic400DefaultSlave#165| state))
(define-fun |Nic400DefaultSlave#166| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 218 207) state)) ; \m_ar_cache
; yosys-smt2-input m_ar_cache 12
; yosys-smt2-wire m_ar_cache 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_cache"], "smtname": "m_ar_cache", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_cache| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#166| state))
(define-fun |Nic400DefaultSlave#167| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) ((_ extract 233 219) state)) ; \m_ar_id
; yosys-smt2-input m_ar_id 15
; yosys-smt2-wire m_ar_id 15
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_id"], "smtname": "m_ar_id", "smtoffset": 0, "type": "input", "width": 15}
(define-fun |Nic400DefaultSlave_n m_ar_id| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) (|Nic400DefaultSlave#167| state))
(define-fun |Nic400DefaultSlave#168| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) ((_ extract 257 234) state)) ; \m_ar_len
; yosys-smt2-input m_ar_len 24
; yosys-smt2-wire m_ar_len 24
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_len"], "smtname": "m_ar_len", "smtoffset": 0, "type": "input", "width": 24}
(define-fun |Nic400DefaultSlave_n m_ar_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (|Nic400DefaultSlave#168| state))
(define-fun |Nic400DefaultSlave#169| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) ((_ extract 260 258) state)) ; \m_ar_lock
; yosys-smt2-input m_ar_lock 3
; yosys-smt2-wire m_ar_lock 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_lock"], "smtname": "m_ar_lock", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_ar_lock| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (|Nic400DefaultSlave#169| state))
(define-fun |Nic400DefaultSlave#170| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 269 261) state)) ; \m_ar_prot
; yosys-smt2-input m_ar_prot 9
; yosys-smt2-wire m_ar_prot 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_prot"], "smtname": "m_ar_prot", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_ar_prot| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#170| state))
(define-fun |Nic400DefaultSlave#171| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 281 270) state)) ; \m_ar_qos
; yosys-smt2-input m_ar_qos 12
; yosys-smt2-wire m_ar_qos 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_qos"], "smtname": "m_ar_qos", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_qos| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#171| state))
(define-fun |Nic400DefaultSlave#172| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 293 282) state)) ; \m_ar_region
; yosys-smt2-input m_ar_region 12
; yosys-smt2-wire m_ar_region 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_region"], "smtname": "m_ar_region", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_ar_region| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#172| state))
(define-fun |Nic400DefaultSlave#173| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 302 294) state)) ; \m_ar_size
; yosys-smt2-input m_ar_size 9
; yosys-smt2-wire m_ar_size 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_size"], "smtname": "m_ar_size", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_ar_size| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#173| state))
; yosys-smt2-input m_ar_valid 3
; yosys-smt2-wire m_ar_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_ar_valid"], "smtname": "m_ar_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_ar_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#138| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#104| state) #b1 #b0) (ite (|Nic400DefaultSlave#70| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#174| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 398 303) state)) ; \m_aw_addr
; yosys-smt2-input m_aw_addr 96
; yosys-smt2-wire m_aw_addr 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_addr"], "smtname": "m_aw_addr", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_aw_addr| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#174| state))
(define-fun |Nic400DefaultSlave#175| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) ((_ extract 404 399) state)) ; \m_aw_burst
; yosys-smt2-input m_aw_burst 6
; yosys-smt2-wire m_aw_burst 6
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_burst"], "smtname": "m_aw_burst", "smtoffset": 0, "type": "input", "width": 6}
(define-fun |Nic400DefaultSlave_n m_aw_burst| ((state |Nic400DefaultSlave_s|)) (_ BitVec 6) (|Nic400DefaultSlave#175| state))
(define-fun |Nic400DefaultSlave#176| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 416 405) state)) ; \m_aw_cache
; yosys-smt2-input m_aw_cache 12
; yosys-smt2-wire m_aw_cache 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_cache"], "smtname": "m_aw_cache", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_cache| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#176| state))
(define-fun |Nic400DefaultSlave#177| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) ((_ extract 431 417) state)) ; \m_aw_id
; yosys-smt2-input m_aw_id 15
; yosys-smt2-wire m_aw_id 15
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_id"], "smtname": "m_aw_id", "smtoffset": 0, "type": "input", "width": 15}
(define-fun |Nic400DefaultSlave_n m_aw_id| ((state |Nic400DefaultSlave_s|)) (_ BitVec 15) (|Nic400DefaultSlave#177| state))
(define-fun |Nic400DefaultSlave#178| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) ((_ extract 455 432) state)) ; \m_aw_len
; yosys-smt2-input m_aw_len 24
; yosys-smt2-wire m_aw_len 24
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_len"], "smtname": "m_aw_len", "smtoffset": 0, "type": "input", "width": 24}
(define-fun |Nic400DefaultSlave_n m_aw_len| ((state |Nic400DefaultSlave_s|)) (_ BitVec 24) (|Nic400DefaultSlave#178| state))
(define-fun |Nic400DefaultSlave#179| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) ((_ extract 458 456) state)) ; \m_aw_lock
; yosys-smt2-input m_aw_lock 3
; yosys-smt2-wire m_aw_lock 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_lock"], "smtname": "m_aw_lock", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_aw_lock| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (|Nic400DefaultSlave#179| state))
(define-fun |Nic400DefaultSlave#180| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 467 459) state)) ; \m_aw_prot
; yosys-smt2-input m_aw_prot 9
; yosys-smt2-wire m_aw_prot 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_prot"], "smtname": "m_aw_prot", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_aw_prot| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#180| state))
(define-fun |Nic400DefaultSlave#181| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 479 468) state)) ; \m_aw_qos
; yosys-smt2-input m_aw_qos 12
; yosys-smt2-wire m_aw_qos 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_qos"], "smtname": "m_aw_qos", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_qos| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#181| state))
(define-fun |Nic400DefaultSlave#182| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 491 480) state)) ; \m_aw_region
; yosys-smt2-input m_aw_region 12
; yosys-smt2-wire m_aw_region 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_region"], "smtname": "m_aw_region", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_aw_region| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#182| state))
(define-fun |Nic400DefaultSlave#183| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) ((_ extract 500 492) state)) ; \m_aw_size
; yosys-smt2-input m_aw_size 9
; yosys-smt2-wire m_aw_size 9
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_size"], "smtname": "m_aw_size", "smtoffset": 0, "type": "input", "width": 9}
(define-fun |Nic400DefaultSlave_n m_aw_size| ((state |Nic400DefaultSlave_s|)) (_ BitVec 9) (|Nic400DefaultSlave#183| state))
; yosys-smt2-input m_aw_valid 3
; yosys-smt2-wire m_aw_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_aw_valid"], "smtname": "m_aw_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_aw_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#47| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#37| state) #b1 #b0) (ite (|Nic400DefaultSlave#26| state) #b1 #b0))))
; yosys-smt2-input m_b_ready 3
; yosys-smt2-wire m_b_ready 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_b_ready"], "smtname": "m_b_ready", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_b_ready| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#50| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#40| state) #b1 #b0) (ite (|Nic400DefaultSlave#29| state) #b1 #b0))))
; yosys-smt2-register $auto$async2sync.cc:253:execute$1603 1
(define-fun |Nic400DefaultSlave_n $auto$async2sync.cc:253:execute$1603| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#7| state)) #b1))
; yosys-smt2-input m_r_ready 3
; yosys-smt2-wire m_r_ready 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_r_ready"], "smtname": "m_r_ready", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_r_ready| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#130| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#96| state) #b1 #b0) (ite (|Nic400DefaultSlave#62| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#184| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) ((_ extract 596 501) state)) ; \m_w_data
; yosys-smt2-input m_w_data 96
; yosys-smt2-wire m_w_data 96
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_data"], "smtname": "m_w_data", "smtoffset": 0, "type": "input", "width": 96}
(define-fun |Nic400DefaultSlave_n m_w_data| ((state |Nic400DefaultSlave_s|)) (_ BitVec 96) (|Nic400DefaultSlave#184| state))
; yosys-smt2-input m_w_last 3
; yosys-smt2-wire m_w_last 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_last"], "smtname": "m_w_last", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_w_last| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#145| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#111| state) #b1 #b0) (ite (|Nic400DefaultSlave#77| state) #b1 #b0))))
(define-fun |Nic400DefaultSlave#185| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) ((_ extract 608 597) state)) ; \m_w_strb
; yosys-smt2-input m_w_strb 12
; yosys-smt2-wire m_w_strb 12
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_strb"], "smtname": "m_w_strb", "smtoffset": 0, "type": "input", "width": 12}
(define-fun |Nic400DefaultSlave_n m_w_strb| ((state |Nic400DefaultSlave_s|)) (_ BitVec 12) (|Nic400DefaultSlave#185| state))
; yosys-smt2-input m_w_valid 3
; yosys-smt2-wire m_w_valid 3
; yosys-smt2-witness {"offset": 0, "path": ["\\m_w_valid"], "smtname": "m_w_valid", "smtoffset": 0, "type": "input", "width": 3}
(define-fun |Nic400DefaultSlave_n m_w_valid| ((state |Nic400DefaultSlave_s|)) (_ BitVec 3) (concat (ite (|Nic400DefaultSlave#143| state) #b1 #b0) (concat (ite (|Nic400DefaultSlave#109| state) #b1 #b0) (ite (|Nic400DefaultSlave#75| state) #b1 #b0))))
; yosys-smt2-input rst 1
; yosys-smt2-wire rst 1
; yosys-smt2-witness {"offset": 0, "path": ["\\rst"], "smtname": "rst", "smtoffset": 0, "type": "input", "width": 1}
(define-fun |Nic400DefaultSlave_n rst| ((state |Nic400DefaultSlave_s|)) Bool (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1))
(define-fun |Nic400DefaultSlave#186| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#70| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#55| state)) #b1) false))) ; $logic_and$probes.v:591$460_Y
(define-fun |Nic400DefaultSlave#187| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#186| state) ((_ extract 7 0) (|Nic400DefaultSlave#168| state)) (|Nic400DefaultSlave#64| state))) ; $0\rd_len[7:0]
(define-fun |Nic400DefaultSlave#188| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#187| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1676
(define-fun |Nic400DefaultSlave#189| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#104| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#57| state)) #b1) false))) ; $logic_and$probes.v:610$467_Y
(define-fun |Nic400DefaultSlave#190| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#189| state) ((_ extract 15 8) (|Nic400DefaultSlave#168| state)) (|Nic400DefaultSlave#98| state))) ; $0\rd_len[15:8]
(define-fun |Nic400DefaultSlave#191| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#190| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1672
(define-fun |Nic400DefaultSlave#192| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#34| state)) #b1) false) (or  (|Nic400DefaultSlave#40| state) false))) ; $logic_and$probes.v:616$470_Y
(define-fun |Nic400DefaultSlave#193| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#192| state) #b0 (|Nic400DefaultSlave#34| state))) ; $procmux$953_Y
(define-fun |Nic400DefaultSlave#194| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#109| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#44| state)) #b1) false))) ; $logic_and$probes.v:614$468_Y
(define-fun |Nic400DefaultSlave#195| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#194| state) false) (or  (|Nic400DefaultSlave#111| state) false))) ; $logic_and$probes.v:614$469_Y
(define-fun |Nic400DefaultSlave#196| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#195| state) #b1 (|Nic400DefaultSlave#193| state))) ; $0\b_pending[1:1]
(define-fun |Nic400DefaultSlave#197| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#196| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1664
(define-fun |Nic400DefaultSlave#198| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#22| state)) #b1) false) (or  (|Nic400DefaultSlave#29| state) false))) ; $logic_and$probes.v:597$463_Y
(define-fun |Nic400DefaultSlave#199| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#198| state) #b0 (|Nic400DefaultSlave#22| state))) ; $procmux$964_Y
(define-fun |Nic400DefaultSlave#200| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#75| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#33| state)) #b1) false))) ; $logic_and$probes.v:595$461_Y
(define-fun |Nic400DefaultSlave#201| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#200| state) false) (or  (|Nic400DefaultSlave#77| state) false))) ; $logic_and$probes.v:595$462_Y
(define-fun |Nic400DefaultSlave#202| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#201| state) #b1 (|Nic400DefaultSlave#199| state))) ; $0\b_pending[0:0]
(define-fun |Nic400DefaultSlave#203| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#202| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1690
(define-fun |Nic400DefaultSlave#204| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#138| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#59| state)) #b1) false))) ; $logic_and$probes.v:629$474_Y
(define-fun |Nic400DefaultSlave#205| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (|Nic400DefaultSlave#204| state) ((_ extract 23 16) (|Nic400DefaultSlave#168| state)) (|Nic400DefaultSlave#132| state))) ; $0\rd_len[23:16]
(define-fun |Nic400DefaultSlave#206| ((state |Nic400DefaultSlave_s|)) (_ BitVec 8) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#205| state) #b00000000)) ; $auto$rtlil.cc:3399:Mux$1674
(define-fun |Nic400DefaultSlave#207| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) #b1 (ite (|Nic400DefaultSlave#138| state) #b1 #b0))) ; $flatten\_threads.$procmux$1163_Y
(define-fun |Nic400DefaultSlave#208| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#130| state) false) (or  (|Nic400DefaultSlave#133| state) false))) ; $flatten\_threads.$logic_and$probes.v:403$698_Y
(define-fun |Nic400DefaultSlave#209| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#208| state) #b1 (|Nic400DefaultSlave#207| state))) ; $flatten\_threads.$procmux$1166_Y
(define-fun |Nic400DefaultSlave#210| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#130| state) false) (or  (|Nic400DefaultSlave#135| state) false))) ; $flatten\_threads.$logic_and$probes.v:405$700_Y
(define-fun |Nic400DefaultSlave#211| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#210| state) #b0 (|Nic400DefaultSlave#209| state))) ; $flatten\_threads.$procmux$1168_Y
(define-fun |Nic400DefaultSlave#212| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) (|Nic400DefaultSlave#211| state) (|Nic400DefaultSlave#207| state))) ; $flatten\_threads.$0\_t4_state[0:0]
(define-fun |Nic400DefaultSlave#213| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#212| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1680
(define-fun |Nic400DefaultSlave#214| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#126| state) #b01 (|Nic400DefaultSlave#15| state))) ; $flatten\_threads.$procmux$1172_Y
(define-fun |Nic400DefaultSlave#215| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#113| state) #b10 (|Nic400DefaultSlave#214| state))) ; $flatten\_threads.$procmux$1174_Y
(define-fun |Nic400DefaultSlave#216| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#126| state) (|Nic400DefaultSlave#215| state) (|Nic400DefaultSlave#214| state))) ; $flatten\_threads.$procmux$1176_Y
(define-fun |Nic400DefaultSlave#217| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#36| state) (|Nic400DefaultSlave#216| state) (|Nic400DefaultSlave#15| state))) ; $flatten\_threads.$procmux$1178_Y
(define-fun |Nic400DefaultSlave#218| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#113| state) #b10 (|Nic400DefaultSlave#217| state))) ; $flatten\_threads.$procmux$1180_Y
(define-fun |Nic400DefaultSlave#219| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#40| state) #b00 (|Nic400DefaultSlave#218| state))) ; $flatten\_threads.$procmux$1182_Y
(define-fun |Nic400DefaultSlave#220| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#113| state) (|Nic400DefaultSlave#219| state) (|Nic400DefaultSlave#218| state))) ; $flatten\_threads.$procmux$1184_Y
(define-fun |Nic400DefaultSlave#221| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#43| state) (|Nic400DefaultSlave#220| state) (|Nic400DefaultSlave#217| state))) ; $flatten\_threads.$procmux$1186_Y
(define-fun |Nic400DefaultSlave#222| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#40| state) #b00 (|Nic400DefaultSlave#221| state))) ; $flatten\_threads.$procmux$1188_Y
(define-fun |Nic400DefaultSlave#223| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#126| state) #b01 (|Nic400DefaultSlave#222| state))) ; $flatten\_threads.$procmux$1190_Y
(define-fun |Nic400DefaultSlave#224| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#40| state) (|Nic400DefaultSlave#223| state) (|Nic400DefaultSlave#222| state))) ; $flatten\_threads.$procmux$1192_Y
(define-fun |Nic400DefaultSlave#225| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#58| state) (|Nic400DefaultSlave#224| state) (|Nic400DefaultSlave#221| state))) ; $flatten\_threads.$0\_t3_state[1:0]
(define-fun |Nic400DefaultSlave#226| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#225| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1682
(define-fun |Nic400DefaultSlave#227| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1) #b1 (ite (|Nic400DefaultSlave#104| state) #b1 #b0))) ; $flatten\_threads.$procmux$1198_Y
(define-fun |Nic400DefaultSlave#228| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#96| state) false) (or  (|Nic400DefaultSlave#99| state) false))) ; $flatten\_threads.$logic_and$probes.v:366$664_Y
(define-fun |Nic400DefaultSlave#229| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#228| state) #b1 (|Nic400DefaultSlave#227| state))) ; $flatten\_threads.$procmux$1201_Y
(define-fun |Nic400DefaultSlave#230| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#96| state) false) (or  (|Nic400DefaultSlave#101| state) false))) ; $flatten\_threads.$logic_and$probes.v:368$666_Y
(define-fun |Nic400DefaultSlave#231| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#230| state) #b0 (|Nic400DefaultSlave#229| state))) ; $flatten\_threads.$procmux$1203_Y
(define-fun |Nic400DefaultSlave#232| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1) (|Nic400DefaultSlave#231| state) (|Nic400DefaultSlave#227| state))) ; $flatten\_threads.$0\_t2_state[0:0]
(define-fun |Nic400DefaultSlave#233| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#232| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1684
(define-fun |Nic400DefaultSlave#234| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#92| state) #b01 (|Nic400DefaultSlave#10| state))) ; $flatten\_threads.$procmux$1207_Y
(define-fun |Nic400DefaultSlave#235| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) #b10 (|Nic400DefaultSlave#234| state))) ; $flatten\_threads.$procmux$1209_Y
(define-fun |Nic400DefaultSlave#236| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#92| state) (|Nic400DefaultSlave#235| state) (|Nic400DefaultSlave#234| state))) ; $flatten\_threads.$procmux$1211_Y
(define-fun |Nic400DefaultSlave#237| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#25| state) (|Nic400DefaultSlave#236| state) (|Nic400DefaultSlave#10| state))) ; $flatten\_threads.$procmux$1213_Y
(define-fun |Nic400DefaultSlave#238| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) #b10 (|Nic400DefaultSlave#237| state))) ; $flatten\_threads.$procmux$1215_Y
(define-fun |Nic400DefaultSlave#239| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#29| state) #b00 (|Nic400DefaultSlave#238| state))) ; $flatten\_threads.$procmux$1217_Y
(define-fun |Nic400DefaultSlave#240| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#79| state) (|Nic400DefaultSlave#239| state) (|Nic400DefaultSlave#238| state))) ; $flatten\_threads.$procmux$1219_Y
(define-fun |Nic400DefaultSlave#241| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#32| state) (|Nic400DefaultSlave#240| state) (|Nic400DefaultSlave#237| state))) ; $flatten\_threads.$procmux$1221_Y
(define-fun |Nic400DefaultSlave#242| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#29| state) #b00 (|Nic400DefaultSlave#241| state))) ; $flatten\_threads.$procmux$1223_Y
(define-fun |Nic400DefaultSlave#243| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#92| state) #b01 (|Nic400DefaultSlave#242| state))) ; $flatten\_threads.$procmux$1225_Y
(define-fun |Nic400DefaultSlave#244| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#29| state) (|Nic400DefaultSlave#243| state) (|Nic400DefaultSlave#242| state))) ; $flatten\_threads.$procmux$1227_Y
(define-fun |Nic400DefaultSlave#245| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#56| state) (|Nic400DefaultSlave#244| state) (|Nic400DefaultSlave#241| state))) ; $flatten\_threads.$0\_t1_state[1:0]
(define-fun |Nic400DefaultSlave#246| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#245| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1686
(define-fun |Nic400DefaultSlave#247| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1) #b1 (ite (|Nic400DefaultSlave#70| state) #b1 #b0))) ; $flatten\_threads.$procmux$1233_Y
(define-fun |Nic400DefaultSlave#248| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#62| state) false) (or  (|Nic400DefaultSlave#65| state) false))) ; $flatten\_threads.$logic_and$probes.v:329$630_Y
(define-fun |Nic400DefaultSlave#249| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#248| state) #b1 (|Nic400DefaultSlave#247| state))) ; $flatten\_threads.$procmux$1236_Y
(define-fun |Nic400DefaultSlave#250| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#62| state) false) (or  (|Nic400DefaultSlave#67| state) false))) ; $flatten\_threads.$logic_and$probes.v:331$632_Y
(define-fun |Nic400DefaultSlave#251| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#250| state) #b0 (|Nic400DefaultSlave#249| state))) ; $flatten\_threads.$procmux$1238_Y
(define-fun |Nic400DefaultSlave#252| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1) (|Nic400DefaultSlave#251| state) (|Nic400DefaultSlave#247| state))) ; $flatten\_threads.$0\_t0_state[0:0]
(define-fun |Nic400DefaultSlave#253| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#252| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1688
(define-fun |Nic400DefaultSlave#254| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#45| state)) #b1) false) (or  (|Nic400DefaultSlave#50| state) false))) ; $logic_and$probes.v:635$477_Y
(define-fun |Nic400DefaultSlave#255| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#254| state) #b0 (|Nic400DefaultSlave#45| state))) ; $procmux$942_Y
(define-fun |Nic400DefaultSlave#256| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#143| state) false) (or  (= ((_ extract 0 0) (|Nic400DefaultSlave#54| state)) #b1) false))) ; $logic_and$probes.v:633$475_Y
(define-fun |Nic400DefaultSlave#257| ((state |Nic400DefaultSlave_s|)) Bool (and (or  (|Nic400DefaultSlave#256| state) false) (or  (|Nic400DefaultSlave#145| state) false))) ; $logic_and$probes.v:633$476_Y
(define-fun |Nic400DefaultSlave#258| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (|Nic400DefaultSlave#257| state) #b1 (|Nic400DefaultSlave#255| state))) ; $0\b_pending[2:2]
(define-fun |Nic400DefaultSlave#259| ((state |Nic400DefaultSlave_s|)) (_ BitVec 1) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#258| state) #b0)) ; $auto$rtlil.cc:3399:Mux$1692
(define-fun |Nic400DefaultSlave#260| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) (|Nic400DefaultSlave#16| state) #b0000000000000000)) ; $flatten\_threads.$procmux$1113_Y
(define-fun |Nic400DefaultSlave#261| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#16| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1601 [15:0]
(define-fun |Nic400DefaultSlave#262| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#130| state) (|Nic400DefaultSlave#261| state) (|Nic400DefaultSlave#260| state))) ; $flatten\_threads.$procmux$1117_Y
(define-fun |Nic400DefaultSlave#263| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#18| state)) #b1) (|Nic400DefaultSlave#262| state) (|Nic400DefaultSlave#260| state))) ; $flatten\_threads.$0\_t4_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#264| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#263| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1666
(define-fun |Nic400DefaultSlave#265| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1) (|Nic400DefaultSlave#11| state) #b0000000000000000)) ; $flatten\_threads.$procmux$1121_Y
(define-fun |Nic400DefaultSlave#266| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#11| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1600 [15:0]
(define-fun |Nic400DefaultSlave#267| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#96| state) (|Nic400DefaultSlave#266| state) (|Nic400DefaultSlave#265| state))) ; $flatten\_threads.$procmux$1125_Y
(define-fun |Nic400DefaultSlave#268| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#13| state)) #b1) (|Nic400DefaultSlave#267| state) (|Nic400DefaultSlave#265| state))) ; $flatten\_threads.$0\_t2_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#269| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#268| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1668
(define-fun |Nic400DefaultSlave#270| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1) (|Nic400DefaultSlave#6| state) #b0000000000000000)) ; $flatten\_threads.$procmux$1129_Y
(define-fun |Nic400DefaultSlave#271| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (bvadd (|Nic400DefaultSlave#6| state) #b0000000000000001)) ; $auto$wreduce.cc:514:run$1602 [15:0]
(define-fun |Nic400DefaultSlave#272| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (|Nic400DefaultSlave#62| state) (|Nic400DefaultSlave#271| state) (|Nic400DefaultSlave#270| state))) ; $flatten\_threads.$procmux$1133_Y
(define-fun |Nic400DefaultSlave#273| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#8| state)) #b1) (|Nic400DefaultSlave#272| state) (|Nic400DefaultSlave#270| state))) ; $flatten\_threads.$0\_t0_loop_cnt_0[15:0]
(define-fun |Nic400DefaultSlave#274| ((state |Nic400DefaultSlave_s|)) (_ BitVec 16) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#273| state) #b0000000000000000)) ; $auto$rtlil.cc:3399:Mux$1670
(define-fun |Nic400DefaultSlave#275| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#160| state) #b01 (|Nic400DefaultSlave#19| state))) ; $flatten\_threads.$procmux$1137_Y
(define-fun |Nic400DefaultSlave#276| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#147| state) #b10 (|Nic400DefaultSlave#275| state))) ; $flatten\_threads.$procmux$1139_Y
(define-fun |Nic400DefaultSlave#277| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#160| state) (|Nic400DefaultSlave#276| state) (|Nic400DefaultSlave#275| state))) ; $flatten\_threads.$procmux$1141_Y
(define-fun |Nic400DefaultSlave#278| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#46| state) (|Nic400DefaultSlave#277| state) (|Nic400DefaultSlave#19| state))) ; $flatten\_threads.$procmux$1143_Y
(define-fun |Nic400DefaultSlave#279| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#147| state) #b10 (|Nic400DefaultSlave#278| state))) ; $flatten\_threads.$procmux$1145_Y
(define-fun |Nic400DefaultSlave#280| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#50| state) #b00 (|Nic400DefaultSlave#279| state))) ; $flatten\_threads.$procmux$1147_Y
(define-fun |Nic400DefaultSlave#281| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#147| state) (|Nic400DefaultSlave#280| state) (|Nic400DefaultSlave#279| state))) ; $flatten\_threads.$procmux$1149_Y
(define-fun |Nic400DefaultSlave#282| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#53| state) (|Nic400DefaultSlave#281| state) (|Nic400DefaultSlave#278| state))) ; $flatten\_threads.$procmux$1151_Y
(define-fun |Nic400DefaultSlave#283| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#50| state) #b00 (|Nic400DefaultSlave#282| state))) ; $flatten\_threads.$procmux$1153_Y
(define-fun |Nic400DefaultSlave#284| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#160| state) #b01 (|Nic400DefaultSlave#283| state))) ; $flatten\_threads.$procmux$1155_Y
(define-fun |Nic400DefaultSlave#285| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#50| state) (|Nic400DefaultSlave#284| state) (|Nic400DefaultSlave#283| state))) ; $flatten\_threads.$procmux$1157_Y
(define-fun |Nic400DefaultSlave#286| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (|Nic400DefaultSlave#60| state) (|Nic400DefaultSlave#285| state) (|Nic400DefaultSlave#282| state))) ; $flatten\_threads.$0\_t5_state[1:0]
(define-fun |Nic400DefaultSlave#287| ((state |Nic400DefaultSlave_s|)) (_ BitVec 2) (ite (= ((_ extract 0 0) (|Nic400DefaultSlave#5| state)) #b1) (|Nic400DefaultSlave#286| state) #b00)) ; $auto$rtlil.cc:3399:Mux$1678
(define-fun |Nic400DefaultSlave_a| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_u| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_i| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_h| ((state |Nic400DefaultSlave_s|)) Bool true)
(define-fun |Nic400DefaultSlave_t| ((state |Nic400DefaultSlave_s|) (next_state |Nic400DefaultSlave_s|)) Bool (and
  (= (|Nic400DefaultSlave#188| state) (|Nic400DefaultSlave#35| next_state)) ; $procdff$1428 $auto$async2sync.cc:253:execute$1641
  (= (|Nic400DefaultSlave#191| state) (|Nic400DefaultSlave#24| next_state)) ; $procdff$1408 $auto$async2sync.cc:253:execute$1633
  (= (|Nic400DefaultSlave#197| state) (|Nic400DefaultSlave#23| next_state)) ; $procdff$1398 $auto$async2sync.cc:253:execute$1629
  (= (|Nic400DefaultSlave#203| state) (|Nic400DefaultSlave#21| next_state)) ; $procdff$1418 $auto$async2sync.cc:253:execute$1637
  (= (|Nic400DefaultSlave#206| state) (|Nic400DefaultSlave#20| next_state)) ; $procdff$1388 $auto$async2sync.cc:253:execute$1625
  (= (|Nic400DefaultSlave#213| state) (|Nic400DefaultSlave#17| next_state)) ; $flatten/_threads.$procdff$1458 $auto$async2sync.cc:253:execute$1611
  (= (|Nic400DefaultSlave#226| state) (|Nic400DefaultSlave#14| next_state)) ; $flatten/_threads.$procdff$1453 $auto$async2sync.cc:253:execute$1609
  (= (|Nic400DefaultSlave#233| state) (|Nic400DefaultSlave#12| next_state)) ; $flatten/_threads.$procdff$1448 $auto$async2sync.cc:253:execute$1607
  (= (|Nic400DefaultSlave#246| state) (|Nic400DefaultSlave#9| next_state)) ; $flatten/_threads.$procdff$1443 $auto$async2sync.cc:253:execute$1605
  (= (|Nic400DefaultSlave#253| state) (|Nic400DefaultSlave#7| next_state)) ; $flatten/_threads.$procdff$1438 $auto$async2sync.cc:253:execute$1603
  (= (|Nic400DefaultSlave#259| state) (|Nic400DefaultSlave#4| next_state)) ; $procdff$1378 $auto$async2sync.cc:253:execute$1621
  (= (|Nic400DefaultSlave#264| state) (|Nic400DefaultSlave#3| next_state)) ; $flatten/_threads.$procdff$1478 $auto$async2sync.cc:253:execute$1619
  (= (|Nic400DefaultSlave#269| state) (|Nic400DefaultSlave#2| next_state)) ; $flatten/_threads.$procdff$1473 $auto$async2sync.cc:253:execute$1617
  (= (|Nic400DefaultSlave#274| state) (|Nic400DefaultSlave#1| next_state)) ; $flatten/_threads.$procdff$1468 $auto$async2sync.cc:253:execute$1615
  (= (|Nic400DefaultSlave#287| state) (|Nic400DefaultSlave#0| next_state)) ; $flatten/_threads.$procdff$1463 $auto$async2sync.cc:253:execute$1613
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
