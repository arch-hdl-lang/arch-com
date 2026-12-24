// Alternative implementation of the MultiWait / DataMemSm top interface.
// The proof driver exposes four existing pipeline nets before elaboration.
`default_nettype none
module RamTop (
  input wire clk, rst, ctrl_permit, ctrl_issue_ready, ctrl_mem_valid,
  input wire [3:0] addr_in, wr_addr,
  input wire wr_en,
  input wire [31:0] wr_data,
  output wire wr_ready, accept, valid,
  output wire [31:0] data_out
);
  wire [31:0] request, response;
  wire occupied, waiting;
  wire read = occupied && !waiting;
  wire conflict = read && (wr_addr == request[3:0]);
  assign wr_ready = !conflict;
  assign accept = !waiting;

  MultiWait pipe (
    .clk(clk), .rst(rst), .addr_in({28'd0, addr_in}), .data_out(data_out),
    .permit(ctrl_permit), .issue_ready(ctrl_issue_ready),
    .mem_valid(waiting && ctrl_mem_valid), .mem_data(response),
    .fetch_addr(request), .fetch_valid_r(occupied),
    .dataaccess_fsm_busy(waiting), .writeback_valid_r(valid)
  );
  DataMemSm ram (
    .clk(clk), .rd_port_en(read), .rd_port_addr(request[3:0]),
    .rd_port_data(response), .wr_port_en(wr_en && !conflict),
    .wr_port_addr(wr_addr), .wr_port_data(wr_data)
  );
endmodule
`default_nettype wire
