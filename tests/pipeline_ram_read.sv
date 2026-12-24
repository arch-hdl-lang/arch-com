// Simulate the same flattened RamTop checked by Lean.
// Re-read address 3 after overwriting it while the first response waits.
module ReadThrough;
  logic clk = 0, rst = 1;
  wire [31:0] observed;
  integer tick, retired = 0;
  wire valid, accept, wr_ready;
  // The conflicting write at dispatch must wait until the next edge.
  RamTop dut (
    .clk(clk), .rst(rst), .addr_in(4'd3), .data_out(observed),
    .ctrl_permit(1'b1), .ctrl_issue_ready(1'b1), .ctrl_mem_valid(tick >= 5),
    .accept(accept), .valid(valid), .wr_ready(wr_ready),
    .wr_en(tick >= 0 && tick <= 2), .wr_addr(4'd3),
    .wr_data(tick == 0 ? 32'h1234 : 32'h5678)
  );

  initial begin
    tick = -1;
    #5 clk = 1;
    #5 clk = 0;
    rst = 0;
    for (tick = 0; tick < 14; tick = tick+1) begin
      #4;
      if (tick <= 2 && wr_ready !== (tick != 1)) $fatal(1, "write arbitration");
      if (tick <= 2 && accept !== (tick != 2)) $fatal(1, "request acceptance");
      if (valid) begin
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
