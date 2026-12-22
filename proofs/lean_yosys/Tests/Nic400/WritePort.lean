import Expose

set_option maxRecDepth 32768
set_option maxHeartbeats 30000000
namespace Nic400.Write
#smt_import "WritePort.smt2"
#smt_prove_unsat 40

#expose_smt
#print axioms checked
end Nic400.Write
