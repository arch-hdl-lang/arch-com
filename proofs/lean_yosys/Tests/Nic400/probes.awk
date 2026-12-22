# This handles only the two pinned SVA templates. Expose the expressions
# inside their original module, before removing translate_off regions.
/translate_off/ {skip=1}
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
  } else if (label ~ /^_auto_no_(over|under)flow$/) {
    if (!sub(/^ +[^ ]+: assert property \(@\(posedge clk\) /,"",expr)) exit 1
    sub(/\)$/,"",expr)
    print "  (* keep *) wire check" label " = " expr ";"
    fifo++
  } else exit 1
}
!skip
END {
  if (skip || threads != (top=="Nic400Read2x2" ? 20 : top=="Nic400DefaultSlave" ? 27 : top=="Nic400SlavePort" ? 15 : 0) ||
      fifo != (top=="IncrHwdataFifo" ? 2 : 0)) exit 1
}
