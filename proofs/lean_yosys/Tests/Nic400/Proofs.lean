import YosysLean

set_option maxRecDepth 16384
set_option maxHeartbeats 12000000

namespace ReadCrossbar
#smt_import "Nic400Read2x2.smt2"
#smt_prove_unsat
#print axioms smtUnsat
end ReadCrossbar

namespace WriteDataBuffer
#smt_import "IncrHwdataFifo.smt2"
#smt_prove_unsat
#print axioms smtUnsat
end WriteDataBuffer

namespace DefaultSlave
#smt_import "Nic400DefaultSlave.smt2"
#smt_prove_unsat
#print axioms smtUnsat
end DefaultSlave

namespace SlavePort
#smt_import "Nic400SlavePort.smt2"
#smt_prove_unsat 30
#print axioms smtUnsat
end SlavePort
