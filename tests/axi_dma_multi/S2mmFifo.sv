`default_nettype none
// S2MM data FIFO — deeper buffer for multi-outstanding AXI4 write.
module S2mmFifo #(
  parameter int  DEPTH      = 256,
  parameter int  DATA_WIDTH = 32
) (
  input logic clk,
  input logic rst,
  input logic push_valid,
  output logic push_ready,
  input logic [DATA_WIDTH-1:0] push_data,
  output logic pop_valid,
  input logic pop_ready,
  output logic [DATA_WIDTH-1:0] pop_data,
  output logic full,
  output logic empty
);

  localparam int PTR_W = $clog2(DEPTH) + 1;
  
  logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];
  logic [PTR_W-1:0]     wr_ptr;
  logic [PTR_W-1:0]     rd_ptr;
  
  // Full when MSBs differ and lower bits match
  assign full        = (wr_ptr[PTR_W-1] != rd_ptr[PTR_W-1]) &&
                       (wr_ptr[PTR_W-2:0] == rd_ptr[PTR_W-2:0]);
  assign empty       = (wr_ptr == rd_ptr);
  assign push_ready  = !full;
  assign pop_valid   = !empty;
  assign pop_data    = mem[rd_ptr[PTR_W-2:0]];
  
  always_ff @(posedge clk) begin
    if (rst) begin
      wr_ptr <= '0;
      rd_ptr <= '0;
    end else begin
      if (push_valid && push_ready) begin
        mem[wr_ptr[PTR_W-2:0]] <= push_data;
        wr_ptr <= wr_ptr + 1;
      end
      if (pop_valid && pop_ready) begin
        rd_ptr <= rd_ptr + 1;
      end
    end
  end
  
  // synopsys translate_off
  // Entries stored, from the pointers
  logic [PTR_W-1:0] _auto_diff;
  logic [PTR_W:0]   _auto_occ;
  logic             _auto_push, _auto_pop;
  assign _auto_diff = wr_ptr - rd_ptr;
  assign _auto_occ  = {1'b0, _auto_diff};
  assign _auto_push = push_valid && push_ready;
  assign _auto_pop  = pop_valid && pop_ready;
  _auto_no_overflow: assert property (@(posedge clk) disable iff (rst) _auto_occ <= DEPTH[PTR_W:0])
    else $fatal(1, "FIFO OVERFLOW: S2mmFifo holds more than DEPTH entries");
  _auto_push_step: assert property (@(posedge clk) disable iff (rst) (_auto_push && !_auto_pop) |=> _auto_occ == $past(_auto_occ) + 1'b1)
    else $fatal(1, "FIFO PUSH STEP: S2mmFifo count did not rise by one after a push");
  _auto_pop_step: assert property (@(posedge clk) disable iff (rst) (_auto_pop && !_auto_push) |=> _auto_occ == $past(_auto_occ) - 1'b1)
    else $fatal(1, "FIFO POP STEP: S2mmFifo count did not fall by one after a pop");
  _auto_hold_step: assert property (@(posedge clk) disable iff (rst) (_auto_push == _auto_pop) |=> _auto_occ == $past(_auto_occ))
    else $fatal(1, "FIFO HOLD STEP: S2mmFifo count changed with no net push or pop");
  _auto_push_valid_hold: assert property (@(posedge clk) disable iff (rst) (push_valid && !push_ready) |=> push_valid)
    else $fatal(1, "FIFO PUSH VALID: S2mmFifo push_valid dropped before push_ready");
  _auto_push_data_hold: assert property (@(posedge clk) disable iff (rst) (push_valid && !push_ready) |=> $stable(push_data))
    else $fatal(1, "FIFO PUSH DATA: S2mmFifo push_data changed while waiting for push_ready");
  _auto_cover_backpressure: cover property (@(posedge clk) disable iff (rst) push_valid && !push_ready);
  _auto_cover_full: cover property (@(posedge clk) disable iff (rst) full);
  // synopsys translate_on

endmodule

`default_nettype wire
