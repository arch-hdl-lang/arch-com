# Extract only the generated one-cycle thread SVA. The reviewed inventory
# pins each label and expected destination independently of the new RTL.
function fail(msg) {
  print top ": " msg > "/dev/stderr"
  failed = 1
  exit 1
}
NR == FNR {
  if ($1 == top) {
    if (NF != 3 || $2 in expected) fail("invalid inventory entry " $0)
    expected[$2] = $3
    count++
  }
  next
}
/translate_off/ {skip=1}
/translate_on/ {skip=0; next}
/_auto_thread_.*: assert property/ {
  id=$1
  sub(/:$/, "", id)
  if (!skip || !(id in expected) || seen[id]++) fail("unexpected assertion " id)
  expr=$0
  if (!sub(/^ +[^ ]+: assert property \(@\(posedge clk\) disable iff \(!rst\) /, "", expr) ||
      !sub(/\)$/, "", expr) || split(expr,p,/ \|=> /) != 2) fail("bad template " id)
  split(id, parts, "_")
  state = "_" parts[4] "_state"
  if (index(p[1], "rst && " state " == ") != 1 ||
      p[2] != state " == " expected[id]) fail("unexpected transition " id)
  print "  (* keep *) wire pre" id " = " p[1] ";"
  print "  (* keep *) wire post" id " = " p[2] ";"
  if (!only || id == only) labels[++n]=id
}
!skip
END {
  if (failed) exit 1
  for (id in expected) if (!seen[id]) fail("missing " id)
  if (skip || !n || n != (only ? 1 : count)) fail("incomplete extraction")
  print "(declare-const s |" top "_s|)" >tail
  print "(declare-const t |" top "_s|)" >tail
  print "(assert (|" top "_t| s t))" >tail
  print "(assert (|" top "_n rst| t))" >tail
  print (only ? "(assert" : "(assert (or") >tail
  for(i=1;i<=n;i++)
    print "(and (|" top "_n _threads.pre" labels[i] "| s) (not (|" top "_n _threads.post" labels[i] "| t)))" >tail
  print (only ? ")\n(check-sat)" : "))\n(check-sat)") >tail
}
