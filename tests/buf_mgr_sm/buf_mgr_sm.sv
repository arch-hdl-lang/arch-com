// Generated BufMgrSm top from arch prove --ram DataMemSm.
module BufMgrSm #(
  parameter int DEPTH = 16,
  parameter int QUEUE_COUNT = 4,
  parameter int DATA_WIDTH = 32,
  parameter int PTR_WIDTH = 4,
  parameter int QN_WIDTH = 2
) (
  input logic clk,
  input logic rst,
  input logic enqueue_valid,
  input logic [QN_WIDTH-1:0] enqueue_queue_number,
  input logic [DATA_WIDTH-1:0] enqueue_data,
  input logic dequeue_valid,
  input logic [QN_WIDTH-1:0] dequeue_queue_number,
  output logic dequeue_resp_valid,
  output logic [DATA_WIDTH-1:0] dequeue_data,
  output logic [4:0] free_count_out,
  output logic init_done,
  output logic enqueue_ready,
  output logic dequeue_ready
);

  logic can_push;
  logic can_pop;
  logic push;
  logic pop;
  logic same_queue;
  logic [3:0] free_wr_ptr;
  logic link_write;
  logic [3:0] successor;
  logic [3:0] head;
  logic [3:0] tail;
  logic [3:0] [3:0] head_arr = 0;
  logic [3:0] [3:0] tail_arr = 0;
  logic [3:0] [4:0] count_arr = 0;
  logic [PTR_WIDTH-1:0] free_rd_ptr = 0;
  logic [4:0] free_count = 0;
  logic setup_done = 0;
  logic [PTR_WIDTH-1:0] setup_ctr = 0;
  logic eq1_valid = 0;
  logic [QN_WIDTH-1:0] eq1_qn = 0;
  logic [DATA_WIDTH-1:0] eq1_data = 0;
  logic [PTR_WIDTH-1:0] eq1_old_tail = 0;
  logic eq1_first = 0;
  logic [3:0] free_slot_rd_data;
  logic [31:0] data_rd_data;
  logic [3:0] next_ptr_rd_data;
  logic dq1_valid = 0;
  logic [QN_WIDTH-1:0] dq1_qn = 0;
  logic dq1_follow = 0;
  logic dq1_data_hit = 0;
  logic [31:0] dq1_data = 0;
  logic dq1_link_hit = 0;
  logic [3:0] dq1_link = 0;
  logic dq2_valid = 0;
  logic [31:0] dq2_data = 0;
  assign can_push = setup_done && free_count != 0;
  assign can_pop = setup_done && count_arr[dequeue_queue_number] != 0;
  assign push = enqueue_valid && can_push;
  assign pop = dequeue_valid && can_pop;
  assign same_queue = enqueue_queue_number == dequeue_queue_number;
  assign free_wr_ptr = (PTR_WIDTH > 4 ? PTR_WIDTH : 4)'(free_rd_ptr + 4'(free_count));
  assign link_write = eq1_valid && !eq1_first;
  assign successor = dq1_link_hit ? dq1_link : next_ptr_rd_data;
  assign head = eq1_valid && eq1_first && eq1_qn == dequeue_queue_number ? free_slot_rd_data : dq1_follow && dq1_qn == dequeue_queue_number ? successor : head_arr[dequeue_queue_number];
  assign tail = eq1_valid && eq1_qn == enqueue_queue_number ? free_slot_rd_data : tail_arr[enqueue_queue_number];
  DataMemSm dmem (
    .clk(clk),
    .wr_port_en(eq1_valid),
    .wr_port_addr(free_slot_rd_data),
    .wr_port_data(eq1_data),
    .rd_port_en(pop),
    .rd_port_addr(head),
    .rd_port_data(data_rd_data)
  );
  NextPtrMemSm nptr (
    .clk(clk),
    .wr_port_en(link_write),
    .wr_port_addr(eq1_old_tail),
    .wr_port_data(free_slot_rd_data),
    .rd_port_en(pop),
    .rd_port_addr(head),
    .rd_port_data(next_ptr_rd_data)
  );
  FreeListMemSm flist (
    .clk(clk),
    .rd_port_en(push),
    .rd_port_addr(free_rd_ptr),
    .wr_port_en(pop || !setup_done),
    .wr_port_addr(setup_done ? free_wr_ptr : setup_ctr),
    .wr_port_data(setup_done ? head : setup_ctr),
    .rd_port_data(free_slot_rd_data)
  );
  always_ff @(posedge clk) begin
    if (rst) begin
      for (int __ri0 = 0; __ri0 < 4; __ri0++) begin
        count_arr[__ri0] <= 0;
      end
      dq1_data <= 0;
      dq1_data_hit <= 0;
      dq1_follow <= 0;
      dq1_link <= 0;
      dq1_link_hit <= 0;
      dq1_qn <= 0;
      dq1_valid <= 0;
      dq2_data <= 0;
      dq2_valid <= 0;
      eq1_data <= 0;
      eq1_first <= 0;
      eq1_old_tail <= 0;
      eq1_qn <= 0;
      eq1_valid <= 0;
      free_count <= 0;
      free_rd_ptr <= 0;
      for (int __ri0 = 0; __ri0 < 4; __ri0++) begin
        head_arr[__ri0] <= 0;
      end
      setup_ctr <= 0;
      setup_done <= 0;
      for (int __ri0 = 0; __ri0 < 4; __ri0++) begin
        tail_arr[__ri0] <= 0;
      end
    end else begin
      if (!setup_done) begin
        setup_ctr <= (PTR_WIDTH > 1 ? PTR_WIDTH : 1)'(setup_ctr + 1);
        if (setup_ctr == 15) begin
          setup_done <= 1'b1;
          free_count <= 16;
        end
      end
      if (push) begin
        free_rd_ptr <= (PTR_WIDTH > 1 ? PTR_WIDTH : 1)'(free_rd_ptr + 1);
        if (!pop) begin
          free_count <= (5 > 1 ? 5 : 1)'(free_count - 1);
        end
      end else if (pop) begin
        free_count <= (5 > 1 ? 5 : 1)'(free_count + 1);
      end
      if (push && !(pop && same_queue)) begin
        count_arr[enqueue_queue_number] <= (5 > 1 ? 5 : 1)'(count_arr[enqueue_queue_number] + 1);
      end
      if (pop && !(push && same_queue)) begin
        count_arr[dequeue_queue_number] <= (5 > 1 ? 5 : 1)'(count_arr[dequeue_queue_number] - 1);
      end
      eq1_valid <= push;
      eq1_qn <= enqueue_queue_number;
      eq1_data <= enqueue_data;
      eq1_old_tail <= tail;
      eq1_first <= count_arr[enqueue_queue_number] == 0 || pop && same_queue && count_arr[enqueue_queue_number] == 1;
      if (eq1_valid) begin
        tail_arr[eq1_qn] <= free_slot_rd_data;
      end
      if (eq1_valid && eq1_first) begin
        head_arr[eq1_qn] <= free_slot_rd_data;
      end
      if (dq1_follow) begin
        head_arr[dq1_qn] <= successor;
      end
      dq1_valid <= pop;
      dq1_qn <= dequeue_queue_number;
      dq1_follow <= pop && count_arr[dequeue_queue_number] > 1;
      dq1_data_hit <= eq1_valid && free_slot_rd_data == head;
      dq1_data <= eq1_data;
      dq1_link_hit <= link_write && eq1_old_tail == head;
      dq1_link <= free_slot_rd_data;
      dq2_valid <= dq1_valid;
      dq2_data <= dq1_data_hit ? dq1_data : data_rd_data;
    end
  end
  assign enqueue_ready = can_push;
  assign dequeue_ready = can_pop;
  assign dequeue_resp_valid = dq2_valid;
  assign dequeue_data = dq2_data;
  assign free_count_out = free_count;
  assign init_done = setup_done;

endmodule
