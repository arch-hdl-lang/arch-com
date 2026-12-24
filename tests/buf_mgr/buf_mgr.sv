module QueueCounts #(
  parameter int NREGS = 256,
  parameter int T = 0
) (
  input logic clk,
  input logic [7:0] read0_addr,
  output logic [14:0] read0_data,
  input logic [7:0] read1_addr,
  output logic [14:0] read1_data,
  input logic write0_en,
  input logic [7:0] write0_addr,
  input logic [14:0] write0_data,
  input logic write1_en,
  input logic [7:0] write1_addr,
  input logic [14:0] write1_data
);

  logic [14:0] rf_data [0:NREGS-1];

  always_ff @(posedge clk) begin
    if (write0_en)
      rf_data[write0_addr] <= write0_data;
    if (write1_en)
      rf_data[write1_addr] <= write1_data;
  end

  always_comb begin
    read0_data = rf_data[read0_addr];
    read1_data = rf_data[read1_addr];
  end

endmodule

module QueueHeads #(
  parameter int NREGS = 256,
  parameter int T = 0
) (
  input logic clk,
  input logic [7:0] read_addr,
  output logic [13:0] read_data,
  input logic write0_en,
  input logic [7:0] write0_addr,
  input logic [13:0] write0_data,
  input logic write1_en,
  input logic [7:0] write1_addr,
  input logic [13:0] write1_data
);

  logic [13:0] rf_data [0:NREGS-1];

  always_ff @(posedge clk) begin
    if (write0_en)
      rf_data[write0_addr] <= write0_data;
    if (write1_en)
      rf_data[write1_addr] <= write1_data;
  end

  always_comb begin
    read_data = rf_data[read_addr];
  end

endmodule

module QueueTails #(
  parameter int NREGS = 256,
  parameter int T = 0
) (
  input logic clk,
  input logic [7:0] read_addr,
  output logic [13:0] read_data,
  input logic write_en,
  input logic [7:0] write_addr,
  input logic [13:0] write_data
);

  logic [13:0] rf_data [0:NREGS-1];

  always_ff @(posedge clk) begin
    if (write_en)
      rf_data[write_addr] <= write_data;
  end

  always_comb begin
    read_data = rf_data[read_addr];
  end

endmodule

module BufMgr #(
  parameter int DEPTH = 16384,
  parameter int QUEUE_COUNT = 256,
  parameter int DATA_WIDTH = 128,
  parameter int PTR_WIDTH = 14,
  parameter int QN_WIDTH = 8
) (
  input logic clk,
  input logic rst,
  input logic enqueue_valid,
  input logic [7:0] enqueue_queue_number,
  input logic [127:0] enqueue_data,
  input logic dequeue_valid,
  input logic [7:0] dequeue_queue_number,
  output logic dequeue_resp_valid,
  output logic [127:0] dequeue_data,
  output logic [14:0] free_count_out,
  output logic init_done,
  output logic enqueue_ready,
  output logic dequeue_ready
);

  logic same_queue;
  logic can_pop;
  logic pop;
  logic can_push;
  logic push;
  logic first;
  logic [13:0] head;
  logic reuse;
  logic [13:0] allocated;
  logic draw;
  logic release_slot;
  logic [7:0] setup_queue;
  logic [14:0] eq_after;
  logic bypass;
  logic [2:0] pending;
  logic fetch;
  logic [13:0] rd;
  logic [13:0] wr;
  logic recycling;
  logic [13:0] recycled;
  logic [13:0] arriving;
  logic [2:0] after_pop;
  logic setup_done = 0;
  logic [13:0] setup_ctr_val;
  logic setup_at_max;
  logic [14:0] free_count = 0;
  logic [13:0] free_rd_ptr = 0;
  logic [13:0] fl_buf0 = 0;
  logic [13:0] fl_buf1 = 0;
  logic [13:0] fl_buf2 = 0;
  logic [13:0] fl_buf3 = 0;
  logic [2:0] fl_buf_count = 0;
  logic fl_pipe_d1 = 0;
  logic fl_pipe_d2 = 0;
  logic bank_d1 = 0;
  logic bank_d2 = 0;
  logic [13:0] fbank0_rd_data;
  logic [13:0] fbank1_rd_data;
  logic [127:0] data_rd_data;
  logic [13:0] next_ptr_rd_data;
  logic dq1_valid = 0;
  logic dq2_valid = 0;
  logic [7:0] dq1_qn = 0;
  logic dq1_follow = 0;
  logic [14:0] eq_count;
  logic [14:0] dq_count;
  logic [13:0] saved_head;
  logic [13:0] tail;
  assign same_queue = enqueue_queue_number == dequeue_queue_number;
  assign can_pop = setup_done && dq_count != 0;
  assign pop = can_pop && dequeue_valid;
  // An accepted pop supplies a slot even if the prefetch FIFO is empty.
  assign can_push = setup_done && (fl_buf_count != 0 || pop);
  assign push = can_push && enqueue_valid;
  assign first = eq_count == 0 || same_queue && pop && eq_count == 1;
  assign head = dq1_follow && dq1_qn == dequeue_queue_number ? next_ptr_rd_data : saved_head;
  assign reuse = push && pop && fl_buf_count == 0;
  assign allocated = reuse ? head : fl_buf0;
  assign draw = push && !reuse;
  assign release_slot = pop && !reuse;
  // Forward the registered successor on a consecutive pop while committing
  // it to the head file. A simultaneous last-pop and push installs allocated
  // through write[1] instead of following an invalid link.
  assign setup_queue = 8'(setup_ctr_val);
  assign eq_after = ($bits(eq_count) > 15 ? $bits(eq_count) : 15)'(eq_count + 15'd1);
  // Accept a new word every cycle while committing the preceding push.
  // A pop of that pending slot must see the pending word, even if the
  // same slot is being allocated again on this edge.
  logic store_valid = 0;
  logic [13:0] store_addr = 0;
  logic [127:0] store_data = 0;
  assign bypass = pop && store_valid && head == store_addr;
  logic bypass_d1 = 0;
  logic bypass_d2 = 0;
  logic [127:0] bypass_data_d1 = 0;
  logic [127:0] bypass_data_d2 = 0;
  // Do not fetch recycled slots until their write has committed.
  assign pending = 3'((3'(fl_buf_count + 3'($unsigned(fl_pipe_d1)))) + 3'($unsigned(fl_pipe_d2)));
  assign fetch = setup_done && pending < 4 && 15'($unsigned(pending)) < free_count;
  assign rd = 14'(free_rd_ptr + 14'($unsigned(pending)));
  assign wr = setup_done ? 14'(free_rd_ptr + 14'(free_count)) : setup_ctr_val;
  assign recycling = release_slot || !setup_done;
  assign recycled = setup_done ? head : setup_ctr_val;
  assign arriving = bank_d2 ? fbank1_rd_data : fbank0_rd_data;
  assign after_pop = 3'(fl_buf_count - 3'($unsigned(draw)));
  SetupCounter setup_ctr (
    .clk(clk),
    .rst(rst),
    .inc(!setup_done),
    .max(14'd16383),
    .value(setup_ctr_val),
    .at_max(setup_at_max)
  );
  QueueHeads heads (
    .clk(clk),
    .read_addr(dequeue_queue_number),
    .read_data(saved_head),
    .write0_en(dq1_follow),
    .write0_addr(dq1_qn),
    .write0_data(next_ptr_rd_data),
    .write1_en(push && first),
    .write1_addr(enqueue_queue_number),
    .write1_data(allocated)
  );
  QueueTails tails (
    .clk(clk),
    .read_addr(enqueue_queue_number),
    .read_data(tail),
    .write_en(push),
    .write_addr(enqueue_queue_number),
    .write_data(allocated)
  );
  QueueCounts counts (
    .clk(clk),
    .read0_addr(enqueue_queue_number),
    .read0_data(eq_count),
    .read1_addr(dequeue_queue_number),
    .read1_data(dq_count),
    .write0_en(!setup_done || push && !(pop && same_queue)),
    .write0_addr(setup_done ? enqueue_queue_number : setup_queue),
    .write0_data(setup_done ? eq_after : 15'd0),
    .write1_en(pop && !(push && same_queue)),
    .write1_addr(dequeue_queue_number),
    .write1_data(($bits(dq_count) > 1 ? $bits(dq_count) : 1)'(dq_count - 1))
  );
  DataMem dmem (
    .clk(clk),
    .wr_port_en(store_valid),
    .wr_port_addr(store_addr),
    .wr_port_data(store_data),
    .rd_port_en(pop && !bypass),
    .rd_port_addr(head),
    .rd_port_data(data_rd_data)
  );
  NextPtrMem nptr (
    .clk(clk),
    .wr_port_en(push && !first),
    .wr_port_addr(tail),
    .wr_port_data(allocated),
    .rd_port_en(pop && dq_count > 1),
    .rd_port_addr(head),
    .rd_port_data(next_ptr_rd_data)
  );
  FreeListBank fbank0 (
    .clk(clk),
    .rd_port_en(fetch && 1'(rd) == 0),
    .rd_port_addr(13'(rd >> 1)),
    .rd_port_data(fbank0_rd_data),
    .wr_port_en(recycling && 1'(wr) == 0),
    .wr_port_addr(13'(wr >> 1)),
    .wr_port_data(recycled)
  );
  FreeListBank fbank1 (
    .clk(clk),
    .rd_port_en(fetch && 1'(rd) == 1),
    .rd_port_addr(13'(rd >> 1)),
    .rd_port_data(fbank1_rd_data),
    .wr_port_en(recycling && 1'(wr) == 1),
    .wr_port_addr(13'(wr >> 1)),
    .wr_port_data(recycled)
  );
  always_ff @(posedge clk) begin
    if (rst) begin
      bank_d1 <= 0;
      bank_d2 <= 0;
      bypass_d1 <= 0;
      bypass_d2 <= 0;
      bypass_data_d1 <= 0;
      bypass_data_d2 <= 0;
      dq1_follow <= 0;
      dq1_qn <= 0;
      dq1_valid <= 0;
      dq2_valid <= 0;
      fl_buf0 <= 0;
      fl_buf1 <= 0;
      fl_buf2 <= 0;
      fl_buf3 <= 0;
      fl_buf_count <= 0;
      fl_pipe_d1 <= 0;
      fl_pipe_d2 <= 0;
      free_count <= 0;
      free_rd_ptr <= 0;
      setup_done <= 0;
      store_addr <= 0;
      store_data <= 0;
      store_valid <= 0;
    end else begin
      if (setup_at_max && !setup_done) begin
        setup_done <= 1'b1;
        free_count <= 16384;
      end
      fl_pipe_d1 <= fetch;
      fl_pipe_d2 <= fl_pipe_d1;
      bank_d1 <= 1'(rd);
      bank_d2 <= bank_d1;
      fl_buf_count <= 3'(after_pop + 3'($unsigned(fl_pipe_d2)));
      if (draw) begin
        fl_buf0 <= fl_buf1;
        fl_buf1 <= fl_buf2;
        fl_buf2 <= fl_buf3;
        free_rd_ptr <= (14 > 1 ? 14 : 1)'(free_rd_ptr + 1);
        if (!release_slot) begin
          free_count <= (15 > 1 ? 15 : 1)'(free_count - 1);
        end
      end else if (release_slot) begin
        free_count <= (15 > 1 ? 15 : 1)'(free_count + 1);
      end
      if (fl_pipe_d2) begin
        if (after_pop == 0) begin
          fl_buf0 <= arriving;
        end else if (after_pop == 1) begin
          fl_buf1 <= arriving;
        end else if (after_pop == 2) begin
          fl_buf2 <= arriving;
        end else begin
          fl_buf3 <= arriving;
        end
      end
      store_valid <= push;
      if (push) begin
        store_addr <= allocated;
        store_data <= enqueue_data;
      end
      // Match the two-cycle DataMem response, including bubbles.
      bypass_d1 <= bypass;
      bypass_d2 <= bypass_d1;
      bypass_data_d1 <= store_data;
      bypass_data_d2 <= bypass_data_d1;
      dq1_valid <= pop;
      dq2_valid <= dq1_valid;
      dq1_qn <= dequeue_queue_number;
      dq1_follow <= pop && dq_count > 1;
    end
  end
  assign dequeue_resp_valid = dq2_valid;
  assign dequeue_data = bypass_d2 ? bypass_data_d2 : data_rd_data;
  assign enqueue_ready = can_push;
  assign dequeue_ready = can_pop;
  assign free_count_out = free_count;
  assign init_done = setup_done;

endmodule
