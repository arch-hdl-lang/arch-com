import Expose
set_option Elab.async false

set_option maxRecDepth 1048576
set_option maxHeartbeats 250000000
namespace Nic400.Fabric
#smt_import "Fabric.smt2"
#smt_prove_unsat 120

#expose_smt
#print axioms checked
end Nic400.Fabric
