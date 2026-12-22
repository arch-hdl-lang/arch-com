import YosysLean
set_option maxRecDepth 16384
set_option maxHeartbeats 8000000
#smt_import "direct-fma-proof.smt2"
#check smtQuery

namespace Inexact
#smt_import "Riscv_flag35_none.smt2"
#check smtQuery
end Inexact
