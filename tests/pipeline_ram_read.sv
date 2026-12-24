// Exercise the Lean RamRun wiring with the actual MultiWait + DataMemSm RTL.
// Re-read address 3 after overwriting it while the first response waits.
module ReadThrough;
  logic clk = 0, rst = 1;
  logic [31:0] reply, observed;
  integer tick, retired = 0;
  wire dispatch = pipe.fetch_valid_r && !pipe.fetch_stall;
  wire writing = tick == 0 || tick == 2;

  MultiWait pipe (
    .clk(clk), .rst(rst), .addr_in(32'd3), .data_out(observed),
    .permit(1'b1), .issue_ready(1'b1),
    .mem_valid(pipe.dataaccess_fsm_busy && tick >= 5), .mem_data(reply)
  );
  DataMemSm ram (
    .clk(clk), .rd_port_en(dispatch), .rd_port_addr(pipe.fetch_addr[3:0]),
    .rd_port_data(reply), .wr_port_en(writing), .wr_port_addr(4'd3),
    .wr_port_data(tick == 0 ? 32'h1234 : 32'h5678)
  );

  initial begin
    tick = -1;
    #5 clk = 1;
    #5 clk = 0;
    rst = 0;
    for (tick = 0; tick < 14; tick = tick+1) begin
      #4;
      if (dispatch && writing) $fatal(1, "unexpected collision");
      if (pipe.writeback_valid_r) begin
        if (observed !== (retired == 0 ? 32'h1234 : 32'h5678))
          $fatal(1, "wrong dispatch snapshot");
        retired = retired + 1;
      end
      #1 clk = 1;
      #5 clk = 0;
    end
    if (retired != 3) $fatal(1, "wrong retirement count");
    $finish;
  end
endmodule
