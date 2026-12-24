// Repeat each payload twice so a payload-only filter cannot implement the mask.
module controller_trace;
  logic clk = 0, rst = 1, hold_input, pause, permit, ack, out_ready;
  integer accepted [0:1];
  integer retired [0:1];
  integer next_id [0:1];
  logic valid [0:1], ready [0:1];
  logic [15:0] result [0:1];
  logic fire [0:1];
  StalledController gold(.clk, .rst, .hold_input, .pause, .out_ready,
    .in_valid(accepted[0] < 128), .data_in(accepted[0][16:1]),
    .in_ready(ready[0]), .data_out(result[0]), .out_valid(valid[0]));
  WaitController gate(.clk, .rst, .hold_input, .pause, .permit, .ack, .out_ready,
    .in_valid(accepted[1] < 128), .data_in(accepted[1][16:1]),
    .in_ready(ready[1]), .data_out(result[1]), .out_valid(valid[1]));

  initial begin
    for (int i=0; i<2; i++) begin
      accepted[i] = 0;
      retired[i] = 0;
      next_id[i] = 0;
    end
    #1 clk = 1;
    #1 clk = 0;
    rst = 0;
    for (int k=0; k<1200; k++) begin
      hold_input = k%7 == 0;
      pause = k%11 == 1;
      permit = k%3 == 0;
      ack = k%5 == 2;
      out_ready = k%4 != 1;
      #1;
      for (int i=0; i<2; i++) begin
        fire[i] = accepted[i] < 128 && ready[i];
        if (valid[i] && out_ready) begin
          if (next_id[i]%4 == 1) next_id[i]++;
          if (next_id[i] >= accepted[i] || result[i] !== next_id[i][16:1])
            $fatal(1, "controller %0d wrong retirement for ID %0d", i, next_id[i]);
          next_id[i]++;
          retired[i]++;
        end
      end
      clk = 1;
      #1 clk = 0;
      for (int i=0; i<2; i++) if (fire[i]) accepted[i]++;
    end
    for (int i=0; i<2; i++)
      if (accepted[i] != 128 || retired[i] != 96)
        $fatal(1, "controller %0d accepted %0d retired %0d", i, accepted[i], retired[i]);
    $finish;
  end
endmodule
