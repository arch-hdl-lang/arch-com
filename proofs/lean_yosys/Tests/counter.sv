module Counter(input clk, input en, output reg [3:0] count = 0);
  always @(posedge clk) if (en) count <= count + 1'b1;
endmodule
