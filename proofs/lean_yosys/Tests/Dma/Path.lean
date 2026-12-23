import Expose
set_option Elab.async false
set_option maxHeartbeats 180000000
set_option maxRecDepth 262144
namespace Dma
#smt_import "Path.smt2"
#smt_prove_unsat 90
#expose_smt
#print axioms checked
end Dma
