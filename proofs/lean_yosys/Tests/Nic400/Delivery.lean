import Refinement

namespace Nic400.RTL
noncomputable section

structure Beat where
  data : BitVec 32
  resp : BitVec 2
  last : Bool

def source (s : State) (j : Bool) : Beat := ⟨srcData s j, srcResp s j, srcLast s j⟩
def output (s : State) (m : Bool) : Beat := ⟨outData s m, outResp s m, outLast s m⟩

-- Independently pin the symbolic selectors to the generated interface.
-- These equalities must fail if a field or lane is swapped in the query.
theorem payload_ports (s : State) (j m : Bool) :
    source s j = (if j then
      ⟨«Nic400Read2x2_n s1_r_data» s, «Nic400Read2x2_n s1_r_resp» s, «Nic400Read2x2_n s1_r_last» s⟩
    else
      ⟨«Nic400Read2x2_n s0_r_data» s, «Nic400Read2x2_n s0_r_resp» s, «Nic400Read2x2_n s0_r_last» s⟩) ∧
    output s m = (if m then
      ⟨«Nic400Read2x2_n m1_r_data» s, «Nic400Read2x2_n m1_r_resp» s, «Nic400Read2x2_n m1_r_last» s⟩
    else
      ⟨«Nic400Read2x2_n m0_r_data» s, «Nic400Read2x2_n m0_r_resp» s, «Nic400Read2x2_n m0_r_last» s⟩) := by
  cases j <;> cases m <;> exact ⟨rfl, rfl⟩

theorem offer_iff (s : State) (m j : Bool) (id : BitVec 3) :
    let rid := if j then «Nic400Read2x2_n s1_r_id» s else «Nic400Read2x2_n s0_r_id» s
    offer s m j id = true ↔
      (if j then «Nic400Read2x2_n s1_r_valid» s else «Nic400Read2x2_n s0_r_valid» s) = true ∧
      rid.extractLsb' 3 1 = (if m then 1#1 else 0#1) ∧ rid.extractLsb' 0 3 = id := by
  cases j <;> cases m <;> simp [offer, routes, YosysLean.equalBits, and_assoc]

theorem received_iff (s : State) (m : Bool) (id : BitVec 3) :
    received s m id = true ↔
      (if m then «Nic400Read2x2_n m1_r_valid» s else «Nic400Read2x2_n m0_r_valid» s) = true ∧
      (if m then «Nic400Read2x2_n m1_r_ready» s else «Nic400Read2x2_n m0_r_ready» s) = true ∧
      (if m then «Nic400Read2x2_n m1_r_id» s else «Nic400Read2x2_n m0_r_id» s) = id := by
  cases m <;> simp [received, readyM, YosysLean.equalBits, and_assoc]

theorem taken_iff (s : State) (m j : Bool) (id : BitVec 3) :
    taken s m j id = true ↔ offer s m j id = true ∧
      (if j then «Nic400Read2x2_n s1_r_ready» s else «Nic400Read2x2_n s0_r_ready» s) = true := by
  cases j <;> simp [taken]

theorem address_ports (s : State) (m j : Bool) :
    masterAddr s m = (if m then «Nic400Read2x2_n m1_ar_addr» s else «Nic400Read2x2_n m0_ar_addr» s) ∧
    slaveAddr s j = (if j then «Nic400Read2x2_n s1_ar_addr» s else «Nic400Read2x2_n s0_ar_addr» s) ∧
    destination s m = ((masterAddr s m).extractLsb' 28 1 == 1#1) := by
  cases m <;> cases j <;> exact ⟨rfl, rfl, rfl⟩

theorem dispatch_iff (s : State) (m j : Bool) (id : BitVec 3) :
    let aid := if j then «Nic400Read2x2_n s1_ar_id» s else «Nic400Read2x2_n s0_ar_id» s
    dispatch s m j id = true ↔
      (if j then «Nic400Read2x2_n s1_ar_valid» s else «Nic400Read2x2_n s0_ar_valid» s) = true ∧
      (if j then «Nic400Read2x2_n s1_ar_ready» s else «Nic400Read2x2_n s0_ar_ready» s) = true ∧
      aid.extractLsb' 3 1 = (if m then 1#1 else 0#1) ∧ aid.extractLsb' 0 3 = id := by
  cases j <;> cases m <;> simp [dispatch, YosysLean.equalBits, and_assoc, and_left_comm, and_comm]

-- k is the same zero-based event index as in Run. Sample zero is reset.
abbrev sample (x : Nat → State) (k : Nat) := x (k+1)

structure Stream (x : Nat → State) (m : Bool) (id : BitVec 3) : Prop where
  prefixes : ∀ n, Run x m id n
  stable : ∀ k, stableR (sample x k) (sample x (k+1)) = true

variable {x : Nat → State} {m j : Bool} {id : BitVec 3} {k : Nat}

structure Rules (s t : State) (m j : Bool) (id : BitVec 3) : Prop where
  invariant : validR t = true
  address : dispatch s m j id = true ↔ issue s m id = true ∧ destination s m = j
  addrMatch : dispatch s m j id = true → slaveAddr s j = masterAddr s m
  grant : taken s m j id = true ↔ offer s m j id = true ∧ winner s m j = true ∧ readyM s m = true
  hold : offer s m j id = true → taken s m j id = false →
    offer t m j id = true ∧ source t j = source s j ∧
      ((readyM s m = true ∨ winner s m j = true) → winner t m j = true)
  forward : taken s m j id = true → received s m id = true ∧ output s m = source s j
  origin : received s m id = true ↔ taken s m j id = true ∨ taken s m (!j) id = true
  exclusive : taken s m j id = true → taken s m (!j) id = false
  finalBeat : retire s m id = true ↔ received s m id = true ∧ outLast s m = true

private theorem localRules (r : Stream x m id) (k : Nat) (j : Bool)
    (inv : validR (sample x k) = true) :
    Rules (sample x k) (sample x (k+1)) m j id := by
  have run := r.prefixes (k+1)
  have step := run.step (k+1) (by omega)
  have now := run.up k (by omega)
  have up := run.up (k+1) (by omega)
  have ar := (refines (fun i _ => i) (r.prefixes k)).1
  have env := run.stable k (by omega)
  have resp := r.stable k
  have h := checked (sample x k) (sample x (k+1)) j m id
  simp only [sample, active, transition] at *
  simp [step, now, up, delivery, inv, ar, env, resp, YosysLean.equalBool,
    YosysLean.equalBits] at h
  obtain ⟨base, addr, addressEq, grant, hold, fwd, origin, excl, last⟩ := h.2
  exact ⟨base, by simp [addr], addressEq, by simp [grant], by simpa [source] using hold,
    by simpa [output, source] using fwd, by simp [origin], excl, by simp [last]⟩

theorem Stream.rules (r : Stream x m id) (k : Nat) (j : Bool) :
    Rules (sample x k) (sample x (k+1)) m j id := by
  apply localRules r
  induction k with
  | zero =>
    have run := r.prefixes 0
    have step := run.step 0 (by omega)
    have now := run.reset
    have up := run.up 0 (by omega)
    have h := checked (x 0) (x 1) j m id
    simp only [active, transition] at *
    simp [step, now, up, delivery] at h
    exact h.2
  | succ k ih => exact (localRules r k j ih).invariant

/-- Each master handshake corresponds to exactly one physical slave
handshake with the correct master prefix and low RID, even under contention. -/
theorem provenance (r : Stream x m id) (h : received (sample x k) m id = true) :
    ∃ j, taken (sample x k) m j id = true ∧ taken (sample x k) m (!j) id = false ∧
      output (sample x k) m = source (sample x k) j := by
  have ex : ∃ j, taken (sample x k) m j id = true := by
    rcases (r.rules k false).origin.mp h with a | b
    · exact ⟨false, a⟩
    · exact ⟨true, b⟩
  obtain ⟨j, take⟩ := ex
  exact ⟨j, take, (r.rules k j).exclusive take, ((r.rules k j).forward take).2⟩

-- If the beat has not transferred, it persists. After a missed ready
-- opportunity, arbitration stays locked on this source until acceptance.
private theorem waiting (r : Stream x m id) {a b : Nat} (ab : a ≤ b)
    (start : offer (sample x a) m j id = true)
    (miss : ∀ u, a ≤ u → u < b → taken (sample x u) m j id = false) :
    offer (sample x b) m j id = true ∧ source (sample x b) j = source (sample x a) j ∧
      (∀ u, a ≤ u → u < b → readyM (sample x u) m = true → winner (sample x b) m j = true) := by
  induction b with
  | zero =>
    have : a = 0 := by omega
    subst a
    exact ⟨start, rfl, fun u _ _ => by omega⟩
  | succ b ih =>
    by_cases eq : a = b+1
    · subst a
      exact ⟨start, rfl, fun u _ _ => by omega⟩
    have le : a ≤ b := by omega
    obtain ⟨valid, payload, lock⟩ := ih le (fun u hu lt => miss u hu (by omega))
    obtain ⟨v, p, w⟩ := (r.rules b j).hold valid (miss b le (by omega))
    refine ⟨v, p.trans payload, fun u lo hi ready => w ?_⟩
    by_cases eq : u = b
    · exact Or.inl (eq ▸ ready)
    · exact Or.inr (lock u lo (by omega) ready)

private theorem earliest (p : Nat → Prop) (ex : ∃ b, p b) :
    ∃ b, p b ∧ ∀ u, u < b → ¬p u := by
  obtain ⟨b, hb⟩ := ex
  induction b using Nat.strongRecOn with
  | ind b ih =>
    by_cases earlier : ∃ u, u < b ∧ p u
    · obtain ⟨u, lt, h⟩ := earlier
      exact ih u lt h
    · exact ⟨b, hb, fun u lt h => earlier ⟨u, lt, h⟩⟩

/-- Two distinct ready cycles suffice, with no bound on their separation.
The payload delivered is the one observed when the beat was first offered. -/
theorem two_ready (r : Stream x m id) {a u v : Nat}
    (start : offer (sample x a) m j id = true)
    (au : a ≤ u) (uv : u < v)
    (one : readyM (sample x u) m = true) (two : readyM (sample x v) m = true) :
    ∃ b, a ≤ b ∧ b ≤ v ∧ taken (sample x b) m j id = true ∧
      received (sample x b) m id = true ∧ output (sample x b) m = source (sample x a) j := by
  have ex : ∃ b, a ≤ b ∧ b ≤ v ∧ taken (sample x b) m j id = true := by
    refine Classical.byContradiction fun no => ?_
    have miss : ∀ b, a ≤ b → b < v → taken (sample x b) m j id = false := by
      intro b lo hi
      cases h : taken (sample x b) m j id with
      | false => rfl
      | true => exact False.elim (no ⟨b, lo, by omega, h⟩)
    obtain ⟨valid, _, lock⟩ := waiting r (by omega : a ≤ v) start miss
    exact no ⟨v, by omega, by omega, (r.rules v j).grant.mpr ⟨valid, lock u au uv one, two⟩⟩
  obtain ⟨b, ⟨lo, hi, take⟩, first⟩ := earliest _ ex
  have miss : ∀ c, a ≤ c → c < b → taken (sample x c) m j id = false := by
    intro c ac cb
    cases h : taken (sample x c) m j id with
    | false => rfl
    | true => exact False.elim (first c cb ⟨ac, by omega, h⟩)
  obtain ⟨recv, out⟩ := (r.rules b j).forward take
  exact ⟨b, lo, hi, take, recv, out.trans (waiting r lo start miss).2.1⟩

/-- Fairness constrains only inputs. The master provides unboundedly many
ready cycles. After a slave accepts an address it eventually presents
a matching final beat. Neither assumption requires a response transfer. -/
structure Fair (x : Nat → State) (m : Bool) (id : BitVec 3) : Prop where
  ready : ∀ a, ∃ u, a ≤ u ∧ readyM (sample x u) m = true
  responds : ∀ a j, dispatch (sample x a) m j id = true →
    ∃ k, a < k ∧ offer (sample x k) m j id = true ∧ srcLast (sample x k) j = true

theorem eventual_beat (r : Stream x m id)
    (ready : ∀ a, ∃ u, a ≤ u ∧ readyM (sample x u) m = true)
    (start : offer (sample x k) m j id = true) :
    ∃ b, k ≤ b ∧ taken (sample x b) m j id = true ∧ received (sample x b) m id = true ∧
      output (sample x b) m = source (sample x k) j := by
  obtain ⟨u, ku, one⟩ := ready k
  obtain ⟨v, uv, two⟩ := ready (u+1)
  obtain ⟨b, kb, _, take, recv, payload⟩ := two_ready r start ku uv one two
  exact ⟨b, kb, take, recv, payload⟩

/-- Only slave-side signals. A slave sends beats for an earlier request
with the same extended RID, and never sends another beat for that request
after its accepted LAST. It need not know the other slave's history. -/
def LegalSources (x : Nat → State) (m : Bool) (id : BitVec 3) : Prop :=
  ∀ b j, taken (sample x b) m j id = true →
    ∃ a, a < b ∧ dispatch (sample x a) m j id = true ∧
      ∀ c, a < c → c < b → taken (sample x c) m j id = true → srcLast (sample x c) j = false

def Pending (x : Nat → State) (m : Bool) (id : BitVec 3) (a b : Nat) : Prop :=
  a < b ∧ issue (sample x a) m id = true ∧
    ∀ c, a < c → c < b → retire (sample x c) m id ≠ true

theorem pending_unique (r : Stream x m id) {a d b : Nat}
    (p : Pending x m id a b) (q : Pending x m id d b) : a = d := by
  have earlier : ∀ i l, Pending x m id i b → Pending x m id l b → i < l → False := by
    intro i l pi pl il
    obtain ⟨u, iu, ul, done⟩ := serialized (r.prefixes b) il pl.1 pi.2.1 pl.2.1
    exact pi.2.2 u iu (Nat.lt_trans ul pl.1) done
  have h : ¬ a < d := earlier a d p q
  have g : ¬ d < a := earlier d a q p
  omega

/-- A legal source's request is still outstanding at the master. If some
other completion had intervened, the earliest such completion would have
to come from the very same slave, contradicting source legality. -/
theorem request_origin (r : Stream x m id) (legal : LegalSources x m id)
    {b : Nat} (recv : received (sample x b) m id = true) :
    ∃ a j, Pending x m id a b ∧ destination (sample x a) m = j ∧
      dispatch (sample x a) m j id = true ∧ slaveAddr (sample x a) j = masterAddr (sample x a) m ∧
      taken (sample x b) m j id = true ∧
      output (sample x b) m = source (sample x b) j := by
  induction b using Nat.strongRecOn with
  | ind b ih =>
    obtain ⟨j, take, _, payload⟩ := provenance r recv
    obtain ⟨a, ab, dispatchA, live⟩ := legal b j take
    obtain ⟨issued, dest⟩ := (r.rules a j).address.mp dispatchA
    refine ⟨a, j, ⟨ab, issued, ?_⟩, dest, dispatchA, (r.rules a j).addrMatch dispatchA, take, payload⟩
    intro c ac cb done
    obtain ⟨u, ⟨au, last⟩, first⟩ := earliest
      (fun u => a < u ∧ retire (sample x u) m id = true) ⟨c, ac, done⟩
    have ub : u < b := by
      have h : ¬ c < u := fun lt => first c lt ⟨ac, done⟩
      omega
    obtain ⟨got, finalOut⟩ := (r.rules u j).finalBeat.mp last
    obtain ⟨d, l, prior, target, _, _, accepted, beat⟩ := ih u ub got
    have eq := pending_unique r prior (show Pending x m id a u from
      ⟨au, issued, fun v av vu h => first v vu ⟨av, h⟩⟩)
    subst d
    have same := target.symm.trans dest
    rw [same] at accepted beat
    have lastEq := congrArg Beat.last beat
    change outLast (sample x u) m = srcLast (sample x u) j at lastEq
    simp [finalOut, live u au ub accepted] at lastEq

/-- Eventual completion of an accepted address, including provenance
of its final response. No bound on the service latency is assumed. -/
theorem eventual_delivery (r : Stream x m id) (fair : Fair x m id)
    (legal : LegalSources x m id) {a : Nat} (issued : issue (sample x a) m id = true) :
    ∃ b j, Pending x m id a b ∧ retire (sample x b) m id = true ∧
      destination (sample x a) m = j ∧ dispatch (sample x a) m j id = true ∧
      slaveAddr (sample x a) j = masterAddr (sample x a) m ∧
      taken (sample x b) m j id = true ∧ output (sample x b) m = source (sample x b) j := by
  let j := destination (sample x a) m
  have sent := (r.rules a j).address.mpr ⟨issued, rfl⟩
  obtain ⟨k, ak, start, last⟩ := fair.responds a j sent
  obtain ⟨v, kv, _, recv, beat⟩ := eventual_beat r fair.ready start
  have finalOut : outLast (sample x v) m = true := (congrArg Beat.last beat).trans last
  have done := (r.rules v j).finalBeat.mpr ⟨recv, finalOut⟩
  obtain ⟨b, ⟨ab, h⟩, first⟩ := earliest
    (fun b => a < b ∧ retire (sample x b) m id = true) ⟨v, by omega, done⟩
  have pending : Pending x m id a b := ⟨ab, issued, fun c ac cb f => first c cb ⟨ac, f⟩⟩
  obtain ⟨d, l, p, dest, dispatchD, addrEq, take, payload⟩ :=
    request_origin r legal ((r.rules b j).finalBeat.mp h).1
  have same := pending_unique r p pending
  subst d
  exact ⟨b, l, pending, h, dest, dispatchD, addrEq, take, payload⟩

#print axioms provenance
#print axioms two_ready
#print axioms eventual_beat
#print axioms request_origin
#print axioms eventual_delivery
end
end Nic400.RTL
