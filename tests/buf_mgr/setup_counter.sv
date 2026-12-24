module SetupCounter (
  input logic clk,
  input logic rst,
  input logic inc,
  input logic [13:0] max,
  output logic [13:0] value,
  output logic at_max
);

  logic [13:0] count_r;
  always_ff @(posedge clk) begin
    if (rst) count_r <= 0;
    else if (inc) begin
      if (count_r == max) count_r <= 0;
      else count_r <= count_r + 1;
    end
  end
  assign value = count_r;
  assign at_max = (count_r == max);

endmodule
