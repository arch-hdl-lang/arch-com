# This handles only the pinned SVA templates. Expose the expressions
# inside their original module, before removing translate_off regions.
/translate_off/ {skip=1}
# The FIFO checks read a count the compiler declares beside them; keep it.
skip && /^ +logic .*_auto_(diff|occ|push|pop)/ {sub(/logic/, "(* keep *) logic"); print; next}
skip && /^ +assign _auto_(diff|occ|push|pop) / {print; next}
/translate_on/ {skip=0; next}
/assert property/ {
  label=$1; sub(/:$/, "", label)
  if (!skip || seen[label]++ || !/\)$/) exit 1
  expr=$0
  if (label ~ /^_auto_thread_t[0-7]_wait_until_s[01](_pending|_complete)?$/ ||
      (top=="Nic400SlavePort" && label ~ /^_auto_thread_t[0-8]_wait_until_s[0-2]$/) ||
      (top=="Nic400DefaultSlave" && label ~ /^_auto_thread_t[0-5]_(branch_s1_b[01]|wait_until_s2_(pending|complete))$/)) {
    if (!sub(/^ +[^ ]+: assert property \(@\(posedge clk\) disable iff \(!rst\) /,"",expr)) exit 1
    sub(/\)$/,"",expr)
    if (split(expr,p,/ \|=> /) != 2 || p[1] !~ /^rst && /) exit 1
    # Reject a permissive OR or any consequent other than one named state.
    if (p[2] !~ /^_t[0-7]_state == _t[0-7]_S[01]_wait_until$/ &&
        !(top=="Nic400SlavePort" && p[2] ~ /^_t[0-8]_state == _t[0-8]_S[0-2]_wait_until$/) &&
        !(top=="Nic400DefaultSlave" && p[2] ~ /^_t[0-5]_state == _t[0-5]_S(1_dispatch|2_wait_until)$/)) exit 1
    print "  (* keep *) wire pre" label " = " p[1] ";"
    print "  (* keep *) wire post" label " = " p[2] ";"
    threads++
  } else if (label == "_auto_no_overflow") {
    if (!sub(/^ +[^ ]+: assert property \(@\(posedge clk\) disable iff \(!rst\) /,"",expr)) exit 1
    sub(/\)$/,"",expr)
    if (expr != "_auto_occ <= DEPTH[PTR_W:0]") exit 1
    print "  (* keep *) wire check" label " = " expr ";"
    fifo++
  } else if (label ~ /^_auto_(push|pop|hold)_step$/) {
    if (!sub(/^ +[^ ]+: assert property \(@\(posedge clk\) disable iff \(!rst\) /,"",expr)) exit 1
    sub(/\)$/,"",expr)
    if (split(expr,p,/ \|=> /) != 2) exit 1
    # The query states each consequent itself, so pin it here.
    want = "_auto_occ == $past(_auto_occ)" (label ~ /push/ ? " + 1'b1" : label ~ /pop/ ? " - 1'b1" : "")
    if (p[2] != want) exit 1
    print "  (* keep *) wire pre" label " = " p[1] ";"
    fifo++
  } else if (label ~ /^_auto_push_(valid|data)_hold$/) {
    # These bind the producer, not the FIFO; with free inputs there is
    # nothing to prove here.
    producer++
  } else exit 1
}
!skip
END {
  if (skip || threads != (top=="Nic400Read2x2" ? 20 : top=="Nic400DefaultSlave" ? 27 : top=="Nic400SlavePort" ? 15 : 0) ||
      fifo != (top=="IncrHwdataFifo" ? 4 : 0) || producer != (top=="IncrHwdataFifo" ? 2 : 0)) exit 1
}
