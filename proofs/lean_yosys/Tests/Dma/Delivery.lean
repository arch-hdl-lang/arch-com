import Trace

namespace Dma
noncomputable section
set_option maxRecDepth 65536
set_option maxHeartbeats 10000000

noncomputable abbrev phase := «AxiDmaTop_n s2mm_fsm.state_r»
noncomputable abbrev startW := «AxiDmaTop_n s2mm_fsm_start_w»
noncomputable abbrev awReady := «AxiDmaTop_n m_axi_s2mm_aw_ready»
noncomputable abbrev bValid := «AxiDmaTop_n m_axi_s2mm_b_valid»
noncomputable abbrev rValid := «AxiDmaTop_n m_axi_mm2s_r_valid»
noncomputable abbrev tValid := «AxiDmaTop_n s_axis_s2mm_tvalid»
noncomputable abbrev arValid := «AxiDmaTop_n m_axi_mm2s_ar_valid»
noncomputable abbrev arReady := «AxiDmaTop_n m_axi_mm2s_ar_ready»
noncomputable abbrev doneW := «AxiDmaTop_n s2mm_done_w»
noncomputable abbrev doneR := «AxiDmaTop_n mm2s_done_w»
noncomputable abbrev Valid (s : State) := (phase s).ule 5 = true
variable {x : Nat → State} {k : Nat} {w : Bool}

noncomputable abbrev rx (s : State) := reading s false = true
noncomputable abbrev tx (s : State) := sending s true = true
noncomputable abbrev idleR := «AxiDmaTop_n mm2s_fsm.state_r»
noncomputable abbrev startR := «AxiDmaTop_n mm2s_fsm_start_w»

private structure Step (s t : State) : Prop where
  legal : Valid s → Valid t
  idle : phase s = 0 → phase t = if startW s then 1 else 0
  waitData : phase s = 1 → (phase t ≠ 1 → phase t = 2) ∧ (depth s true ≠ 0 → phase t = 2)
  addr : phase s = 2 → aws s = awReady s ∧ phase t = if aws s then 3 else 2
  reply : phase s = 4 → bs s = bValid s ∧ phase t = if bs s then 5 else 4
  finish : phase s = 5 → phase t = 0
  doneWrite : doneW t = bs s
  launch : idleR s = 0 → startR s = true → arValid t = true
  addrR : arValid s = true → ars s = arReady s ∧ (ars s = false → arValid t = true)
  beginR : ars s = true → rx t
  holdR : rx s → ars s = false ∧ reading t false = !rlasts s
  doneRead : doneR t = rlasts s
  holdW : tx s → getBeat s true = false → tx t
  waitB : getBeat s true = true → lastPin s true = true → bWait t true = true
  fillW : depth s true = 0 → putBeat s true = tValid s
  fillR : rx s → depth s false = 0 → putBeat s false = rValid s
  sendW : tx s → depth s true ≠ 0 → outValid s true = true
  sendR : depth s false ≠ 0 → outValid s false = true

private theorem step (r : Run x) (k : Nat) : Step (atCycle x k) (atCycle x (k+1)) := by
  have h := checked (atCycle x k) (atCycle x (k+1)) true 0
  have off := r.active k
  unfold rst at off
  unfold atCycle at h
  simp [r.step (k+1),off,YosysLean.equalBits,YosysLean.equalBool] at h
  obtain ⟨a,b,c,d,e,f,g,i,j,l,m,n,o,p,q,u,v,y⟩ := h.1.1
  exact ⟨a,b,c,d,e,f,g,i,j,l,m,n,o,p,q,u,v,y⟩

private theorem legal (r : Run x) (k : Nat) : Valid (atCycle x k) := by
  induction k with
  | zero =>
    have h := checked (x 0) (x 1) true 0
    have onR := r.reset
    unfold rst at onR
    simp [r.step 0,onR,YosysLean.equalBits,YosysLean.equalBool] at h
    exact h.1.1
  | succ k ih => exact (step r k).legal ih

def Later (x : Nat → State) (k : Nat) (p : State → Prop) :=
  ∃ j, k ≤ j ∧ p (atCycle x j)

-- Fairness constrains input pins, never a future DMA handshake.
def Sink (x : Nat → State) (w : Bool) :=
  ∀ k, outValid (atCycle x k) w = true → Later x k (fun s => outReady s w = true)

structure ReadFair (x : Nat → State) : Prop where
  sink : Sink x false
  address : ∀ k, arValid (atCycle x k) = true → Later x k (fun s => arReady s = true)
  source : ∀ k, rx (atCycle x k) → Later x k (fun s => rValid s = true)

structure WriteFair (x : Nat → State) : Prop where
  sink : Sink x true
  address : ∀ k, phase (atCycle x k) = 2 → Later x k (fun s => awReady s = true)
  source : ∀ k, (phase (atCycle x k) = 1 ∨ tx (atCycle x k)) → depth (atCycle x k) true = 0 →
    Later x k (fun s => tValid s = true)
  response : ∀ k, phase (atCycle x k) = 4 → Later x k (fun s => bValid s = true)

-- The stream is allowed to pre-fill even without an active command.
def Scheduled (x : Nat → State) :=
  ∀ k, phase (atCycle x k) = 0 → depth (atCycle x k) true ≠ 0 →
    Later x k (fun s => startW s = true)

private theorem persist (p : Nat → Prop) (init : p k)
    (next : ∀ j, k ≤ j → p j → p (j+1)) : ∀ j, k ≤ j → p j := by
  intro j hj
  induction hj with
  | refl => exact init
  | step h ih => exact next _ h ih

private theorem service (r : Run x) (fair : Sink x w) (valid : outValid (atCycle x k) w = true) :
    Later x k (fun s => getBeat s w = true) := by
  obtain ⟨j,le,ready⟩ := fair k valid
  refine Classical.byContradiction fun no => ?_
  have held := persist (fun i => outValid (atCycle x i) w = true) (k := k) valid (by
    intro i ki v
    apply (stall_stability r w i v _).1
    cases e : outReady (atCycle x i) w with
    | false => rfl
    | true => exact False.elim (no ⟨i,ki,Bool.and_eq_true_iff.mpr ⟨v,e⟩⟩))
  exact no ⟨j,le,Bool.and_eq_true_iff.mpr ⟨held j le,ready⟩⟩

noncomputable abbrev input (x : Nat → State) (w : Bool) := log x w putBeat incoming
noncomputable abbrev output (x : Nat → State) (w : Bool) := log x w getBeat outgoing

private theorem grows (x : Nat → State) (w : Bool) (eventPin : State → Bool → Bool)
    (value : State → Bool → Word) {i j : Nat} (le : i ≤ j) :
    log x w eventPin value i <+: log x w eventPin value j := by
  induction le with
  | refl => exact List.prefix_refl _
  | step h ih => rw [log]; exact ih.trans (List.prefix_append _ _)

private theorem queued (r : Run x) (i j : Nat) (le : i ≤ j)
    (lag : (output x w j).length < (input x w i).length) : depth (atCycle x j) w ≠ 0 := by
  have a := (grows x w putBeat incoming le).length_le
  have e := conservation r w j
  intro zero
  simp [zero] at e
  simp only [output,input] at lag
  omega

def Delivered (x : Nat → State) (w : Bool) (n : Nat) :=
  ∃ j, n ≤ j ∧ input x w n <+: output x w j

/-- Catch up to any fixed input prefix even if more words keep arriving. -/
private theorem catchUp (r : Run x)
    (progress : ∀ i, depth (atCycle x i) w ≠ 0 → Later x i (fun s => getBeat s w = true))
    (n : Nat) : Delivered x w n := by
  suffices ∀ m, m ≤ (input x w n).length → ∃ j, n ≤ j ∧ m ≤ (output x w j).length by
    obtain ⟨j,nj,le⟩ := this _ (Nat.le_refl _)
    refine ⟨j,nj,List.prefix_of_prefix_length_le (grows x w putBeat incoming nj) ?_ le⟩
    rw [ordered_payloads r]
    exact List.prefix_append _ _
  intro m
  induction m with
  | zero => exact fun _ => ⟨n,Nat.le_refl _,Nat.zero_le _⟩
  | succ m ih =>
    intro lt
    obtain ⟨i,ni,mi⟩ := ih (by omega)
    by_cases enough : m+1 ≤ (output x w i).length
    · exact ⟨i,ni,enough⟩
    obtain ⟨j,ij,get⟩ := progress i (queued r n i ni (by omega))
    have le := (grows x w getBeat outgoing ij).length_le
    refine ⟨j+1,by omega,?_⟩
    simp [output,log,event,get]
    exact Nat.le_trans mi le

theorem read_delivery (r : Run x) (sink : Sink x false) (n : Nat) : Delivered x false n :=
  catchUp r (fun i ne => service r sink ((step r i).sendR ne)) n

private theorem quiet (x : Nat → State) (w : Bool)
    (no : ∀ j, k ≤ j → putBeat (atCycle x j) w = false) :
    ∀ j, k ≤ j → input x w j = input x w k := by
  apply persist (fun j => input x w j = input x w k) (k := k) rfl
  intro j le ih
  simpa [input,log,event,no j le] using ih

private theorem empty_next (r : Run x) (empty : depth (atCycle x k) w = 0) :
    depth (atCycle x (k+1)) w = bit (putBeat (atCycle x k) w) := by
  have h := transfer (r.step (k+1)) (r.active k) (bound r w k)
  have g : getBeat (atCycle x k) w = false := by
    simpa using (show getBeat (atCycle x k) w ≠ true from fun t => h.nonempty t empty)
  have up : depth (atCycle x (k+1)) w = tailSize (atCycle x k) w + bit (putBeat (atCycle x k) w) := h.update
  simp [up,tailSize,g,empty,bit]

private theorem nextRead (r : Run x) (f : ReadFair x) (h : rx (atCycle x k)) :
    Later x k (fun s => putBeat s false = true) := by
  refine Classical.byContradiction fun no => ?_
  have none (j) (le : k ≤ j) : putBeat (atCycle x j) false = false := by
    simpa using (show putBeat (atCycle x j) false ≠ true from fun t => no ⟨j,le,t⟩)
  have active := persist (fun i => rx (atCycle x i)) (k := k) h (by
    intro i ki hi
    unfold rx
    rw [((step r i).holdR hi).2]
    simp [rlasts,endR,none i ki])
  obtain ⟨i,ki,caught⟩ := read_delivery r f.sink k
  obtain ⟨j,ij,v⟩ := f.source i (active i ki)
  have kj := Nat.le_trans ki ij
  have len := caught.length_le
  have up := (grows x false getBeat outgoing ij).length_le
  have same := quiet x false none j kj
  have size := conservation r false j
  simp only [input,output] at same len
  have eqLen := congrArg List.length same
  have zero : depth (atCycle x j) false = 0 := by
    apply BitVec.eq_of_toNat_eq
    change _ = 0
    omega
  exact Bool.noConfusion ((none j kj).symm.trans (((step r j).fillR (active j kj) zero).trans v))

private theorem first {p : Nat → Prop} (h : ∃ j, k ≤ j ∧ p j) :
    ∃ j, k ≤ j ∧ p j ∧ ∀ u, k ≤ u → u < j → ¬p u := by
  obtain ⟨j,kj,hj⟩ := h
  induction j using Nat.strongRecOn with
  | ind j ih =>
    by_cases e : ∃ u, k ≤ u ∧ u < j ∧ p u
    · obtain ⟨u,ku,uj,hu⟩ := e
      exact ih u uj ku hu
    · exact ⟨j,kj,hj,fun u ku uj hu => e ⟨u,ku,uj,hu⟩⟩

private theorem untilFirst (p : Nat → Prop) (start : p k) {j : Nat} (le : k ≤ j)
    (next : ∀ i, k ≤ i → i < j → p i → p (i+1)) : p j := by
  have held := persist (fun i => i ≤ j → p i) (k := k) (fun _ => start)
    (fun i ki ih hi => next i ki hi (ih (by omega)))
  exact held j le (Nat.le_refl _)

private theorem finalRead (r : Run x) (f : ReadFair x) {credit : Nat → Nat}
    (c : ReadContract x credit) (active : rx (atCycle x k)) :
    Later x k (fun s => rlasts s = true) := by
  generalize he : credit k = n
  induction n using Nat.strongRecOn generalizing k with
  | ind n ih =>
    obtain ⟨j,kj,put,earlier⟩ := first (p := fun i => putBeat (atCycle x i) false = true)
      (nextRead r f active)
    have up (i) (a : rx (atCycle x i)) : credit (i+1) = credit i - num (putBeat (atCycle x i) false) := by
      simpa [wordsR,((step r i).holdR a).1] using c.step i
    obtain ⟨busy,eqn⟩ := untilFirst (fun i => rx (atCycle x i) ∧ credit i = n) ⟨active,he⟩ kj (by
      intro i ki ij prev
      have miss : putBeat (atCycle x i) false = false := by simpa using earlier i ki ij
      refine ⟨?_,?_⟩
      · unfold rx
        rw [((step r i).holdR prev.1).2]
        simp [rlasts,endR,miss]
      · simp [up i prev.1,miss,num,prev.2])
    cases last : rlasts (atCycle x j) with
    | true => exact ⟨j,kj,last⟩
    | false =>
      have pos := (c.valid j put).1
      have lt : credit (j+1) < n := by rw [up j busy,put]; simp [num]; omega
      have again : rx (atCycle x (j+1)) := by
        unfold rx
        rw [((step r j).holdR busy).2,last]; rfl
      obtain ⟨u,ju,t⟩ := ih _ lt again rfl
      exact ⟨u,by omega,t⟩

private theorem nextWrite (r : Run x) (f : WriteFair x) (active : tx (atCycle x k)) :
    Later x k (fun s => getBeat s true = true) := by
  refine Classical.byContradiction fun no => ?_
  have miss (j) (le : k ≤ j) : getBeat (atCycle x j) true = false := by
    simpa using (show getBeat (atCycle x j) true ≠ true from fun t => no ⟨j,le,t⟩)
  have held := persist (fun i => tx (atCycle x i)) (k := k) active
    (fun i ki act => (step r i).holdW act (miss i ki))
  have empty (i) (ki : k ≤ i) : depth (atCycle x i) true = 0 := by
    refine Classical.byContradiction fun ne => ?_
    obtain ⟨j,ij,get⟩ := service r f.sink ((step r i).sendW (held i ki) ne)
    exact no ⟨j,by omega,get⟩
  obtain ⟨j,kj,v⟩ := f.source k (.inr active) (empty k (Nat.le_refl _))
  have e := empty_next r (empty j kj)
  rw [empty _ (by omega),(step r j).fillW (empty j kj),v] at e
  contradiction

private theorem debit (r : Run x) (active : tx (atCycle x k)) (h : wEnd (atCycle x k) = false) :
    tx (atCycle x (k+1)) ∧ (leftW (atCycle x k) true).toNat =
      (leftW (atCycle x (k+1)) true).toNat + num (getBeat (atCycle x k) true) := by
  have wr := (cycle_balance r k).wr
  have b := (cycle_balance r k).beats
  unfold tx at active
  rw [active,h] at wr
  change 1 + num (aws _) = num (sending _ true) + 0 at wr
  have a : aws (atCycle x k) = false := by
    cases e : aws (atCycle x k) with
    | false => rfl
    | true => rw [e] at wr; simp [num] at wr; split at wr <;> contradiction
  have z : (requested (atCycle x k) true).toNat = 0 := by
    unfold aws at a
    unfold aw at a
    simp only [requested,a]
    rfl
  rw [z,Nat.add_zero] at b
  refine ⟨?_,b⟩
  unfold tx
  cases e : sending (atCycle x (k+1)) true with
  | true => rfl
  | false => simp [a,e,num] at wr

private theorem finalWrite (r : Run x) (f : WriteFair x) (active : tx (atCycle x k)) :
    Later x k (fun s => wEnd s = true) := by
  generalize he : (leftW (atCycle x k) true).toNat = n
  induction n using Nat.strongRecOn generalizing k with
  | ind n ih =>
    obtain ⟨j,kj,get,earlier⟩ := first (p := fun i => getBeat (atCycle x i) true = true)
      (nextWrite r f active)
    obtain ⟨busy,eqn⟩ := untilFirst (fun i => tx (atCycle x i) ∧ (leftW (atCycle x i) true).toNat = n)
      ⟨active,he⟩ kj (by
        intro i ki ij prev
        have miss : getBeat (atCycle x i) true = false := by simpa using earlier i ki ij
        obtain ⟨act,eq⟩ := debit r prev.1 (by simp [wEnd,miss])
        exact ⟨act,by simpa [miss,num,prev.2] using eq.symm⟩)
    cases last : wEnd (atCycle x j) with
    | true => exact ⟨j,kj,last⟩
    | false =>
      obtain ⟨again,e⟩ := debit r busy last
      have lt : (leftW (atCycle x (j+1)) true).toNat < n := by
        rw [get] at e; simp [num] at e; omega
      obtain ⟨u,ju,t⟩ := ih _ lt again rfl
      exact ⟨u,by omega,t⟩

private theorem waitB (r : Run x) (f : WriteFair x) (wait : phase (atCycle x k) = 4) :
    ∃ j, k ≤ j ∧ bs (atCycle x j) = true ∧ phase (atCycle x (j+1)) = 5 := by
  obtain ⟨j,le,v,earlier⟩ := first (p := fun i => bValid (atCycle x i) = true) (f.response k wait)
  have atJ := untilFirst (fun i => phase (atCycle x i) = 4) wait le (by
    intro i ki ij state
    obtain ⟨eq,up⟩ := (step r i).reply state
    simp [up,eq,earlier i ki ij])
  obtain ⟨eq,up⟩ := (step r j).reply atJ
  exact ⟨j,le,eq.trans v,by simp [up,eq,v]⟩

private theorem waitAW (r : Run x) (f : WriteFair x) (addr : phase (atCycle x k) = 2) :
    ∃ j, k ≤ j ∧ aws (atCycle x j) = true ∧ tx (atCycle x (j+1)) := by
  obtain ⟨j,le,ready,earlier⟩ := first (p := fun i => awReady (atCycle x i) = true) (f.address k addr)
  have atJ := untilFirst (fun i => phase (atCycle x i) = 2) addr le (by
    intro i ki ij state
    obtain ⟨eq,up⟩ := (step r i).addr state
    simp [up,eq,earlier i ki ij])
  obtain ⟨eq,up⟩ := (step r j).addr atJ
  have ph : phase (atCycle x (j+1)) = 3 := by simp [up,eq,ready]
  exact ⟨j,le,eq.trans ready,by simpa [tx,sending,YosysLean.equalBits,phase] using ph⟩

private theorem waitData (r : Run x) (f : WriteFair x) (wait : phase (atCycle x k) = 1) :
    Later x k (fun s => phase s = 2) := by
  refine Classical.byContradiction fun no => ?_
  have stay := persist (fun i => phase (atCycle x i) = 1) (k := k) wait (by
    intro i ki st
    refine Classical.byContradiction fun moved => ?_
    exact no ⟨i+1,by omega,((step r i).waitData st).1 moved⟩)
  have empty (i) (ki : k ≤ i) : depth (atCycle x i) true = 0 :=
    Classical.byContradiction fun ne => no ⟨i+1,by omega,((step r i).waitData (stay i ki)).2 ne⟩
  obtain ⟨j,kj,v⟩ := f.source k (.inl wait) (empty k (Nat.le_refl _))
  have e := empty_next r (empty j kj)
  rw [empty _ (by omega),(step r j).fillW (empty j kj),v] at e
  contradiction

/-- Each accepted AR reaches an accepted RLAST, then the complete input
prefix through that beat (including the TLAST bit) reaches the stream. -/
theorem read_burst (r : Run x) (f : ReadFair x) {credit : Nat → Nat}
    (c : ReadContract x credit) (accepted : ars (atCycle x k) = true) :
    ∃ j, k < j ∧ rlasts (atCycle x j) = true ∧
      (∀ u, k < u → u < j → rlasts (atCycle x u) ≠ true) ∧ doneR (atCycle x (j+1)) = true ∧
      Delivered x false (j+1) := by
  obtain ⟨j,kj,last,prior⟩ := first (p := fun i => rlasts (atCycle x i) = true)
    (finalRead r f c ((step r k).beginR accepted))
  exact ⟨j,kj,last,prior,(step r j).doneRead.trans last,read_delivery r f.sink _⟩

theorem read_start (r : Run x) (f : ReadFair x) {credit : Nat → Nat}
    (c : ReadContract x credit) (idle : idleR (atCycle x k) = 0)
    (start : startR (atCycle x k) = true) :
    ∃ a j, k < a ∧ a < j ∧ ars (atCycle x a) = true ∧ rlasts (atCycle x j) = true ∧
      doneR (atCycle x (j+1)) = true ∧ Delivered x false (j+1) := by
  have v := (step r k).launch idle start
  obtain ⟨a,ka,ready,earlier⟩ := first (p := fun i => arReady (atCycle x i) = true)
    (f.address (k+1) v)
  have held := untilFirst (fun i => arValid (atCycle x i) = true) v ka (by
    intro i ki ia valid
    obtain ⟨eq,keep⟩ := (step r i).addrR valid
    exact keep (by simpa [eq] using earlier i ki ia))
  have ar := ((step r a).addrR held).1.trans ready
  obtain ⟨j,aj,last,_,done,drained⟩ := read_burst r f c ar
  exact ⟨a,j,ka,aj,ar,last,done,drained⟩

private theorem launched (r : Run x) (accepted : aws (atCycle x k) = true) :
    tx (atCycle x (k+1)) := by
  have h := checked (atCycle x k) (atCycle x (k+1)) true 0
  have off := r.active k
  unfold rst at off
  unfold atCycle at h
  simp [r.step (k+1),off,YosysLean.equalBits,YosysLean.equalBool] at h
  obtain ⟨_,_,_,_,_,_,_,_,_,write⟩ := h.2 (bound r true k)
  have inv : wInv (atCycle x k) true = true := by
    cases k with
    | zero => exact (init r true).2.2.2.1
    | succ k => exact (cycle_balance r k).inv
  obtain ⟨_,_,_,_,_,_,up,_⟩ := write inv
  unfold tx atCycle
  unfold aws atCycle at accepted
  rw [up,accepted]; rfl

private theorem finishWrite (r : Run x) (f : WriteFair x) (active : tx (atCycle x k)) :
    ∃ j b, k ≤ j ∧ j < b ∧ wEnd (atCycle x j) = true ∧
      (∀ u, k ≤ u → u < j → wEnd (atCycle x u) ≠ true) ∧
      bs (atCycle x b) = true ∧ doneW (atCycle x (b+1)) = true := by
  obtain ⟨j,kj,last,prior⟩ := first (p := fun i => wEnd (atCycle x i) = true)
    (finalWrite r f active)
  obtain ⟨get,fin⟩ := Bool.and_eq_true_iff.mp last
  have ph : phase (atCycle x (j+1)) = 4 := by
    simpa [bWait,YosysLean.equalBits,phase] using (step r j).waitB get fin
  obtain ⟨b,jb,ack,_⟩ := waitB r f ph
  exact ⟨j,b,kj,jb,last,prior,ack,(step r b).doneWrite.trans ack⟩

/-- The first WLAST after the accepted address is followed by B and DONE.
No further start command is needed to complete this transaction. -/
theorem write_burst (r : Run x) (f : WriteFair x) (accepted : aws (atCycle x k) = true) :
    ∃ j b, k < j ∧ j < b ∧ wEnd (atCycle x j) = true ∧
      (∀ u, k < u → u < j → wEnd (atCycle x u) ≠ true) ∧
      bs (atCycle x b) = true ∧ doneW (atCycle x (b+1)) = true :=
  finishWrite r f (launched r accepted)

theorem write_start (r : Run x) (f : WriteFair x) (idle : phase (atCycle x k) = 0)
    (start : startW (atCycle x k) = true) :
    ∃ a j b, k < a ∧ a < j ∧ j < b ∧ aws (atCycle x a) = true ∧
      wEnd (atCycle x j) = true ∧ bs (atCycle x b) = true ∧ doneW (atCycle x (b+1)) = true := by
  have wait : phase (atCycle x (k+1)) = 1 := by rw [(step r k).idle idle,start]; rfl
  obtain ⟨i,ki,addr⟩ := waitData r f wait
  obtain ⟨a,ia,aw,_⟩ := waitAW r f addr
  obtain ⟨j,b,aj,jb,last,_,ack,done⟩ := write_burst r f aw
  exact ⟨a,j,b,by omega,aj,jb,aw,last,ack,done⟩

private theorem transmitting (r : Run x) {j : Nat} (hg : getBeat (atCycle x j) true = true) :
    tx (atCycle x j) := by
  have valid := (Bool.and_eq_true_iff.mp (show (outValid (atCycle x j) true &&
    outReady (atCycle x j) true) = true from hg)).1
  have law := checked (atCycle x j) (atCycle x (j+1)) true 0
  have off := r.active j
  unfold rst at off
  unfold atCycle at law
  simp [r.step (j+1),off,YosysLean.equalBits,YosysLean.equalBool] at law
  obtain ⟨_,_,_,_,_,_,_,eq,_⟩ := law.2 (bound r true j)
  unfold atCycle at valid
  rw [eq] at valid
  simpa [tx,atCycle] using (Bool.and_eq_true_iff.mp valid).2

private theorem dispatch (r : Run x) (f : WriteFair x) (sched : Scheduled x)
    (queued : depth (atCycle x k) true ≠ 0) : Later x k tx := by
  have fromAW (i) (state : phase (atCycle x i) = 2) : Later x i tx := by
    obtain ⟨j,ij,_,h⟩ := waitAW r f state
    exact ⟨j+1,by omega,h⟩
  have fromWait (i) (state : phase (atCycle x i) = 1) : Later x i tx := by
    obtain ⟨j,ij,addr⟩ := waitData r f state
    obtain ⟨u,ju,h⟩ := fromAW j addr
    exact ⟨u,by omega,h⟩
  refine Classical.byContradiction fun no => ?_
  have ne (i) (ki : k ≤ i) : depth (atCycle x i) true ≠ 0 := by
    have still := persist (fun j => depth (atCycle x j) true ≠ 0) (k := k) queued (by
      intro j kj was
      have quiet : getBeat (atCycle x j) true = false := by
        cases hg : getBeat (atCycle x j) true with
        | false => rfl
        | true =>
          exact False.elim (no ⟨j,kj,transmitting r hg⟩)
      have up : depth (atCycle x (j+1)) true = tailSize (atCycle x j) true +
          bit (putBeat (atCycle x j) true) :=
        (transfer (r.step (j+1)) (r.active j) (bound r true j)).update
      have safe : ∀ (d : Index) (b : Bool), d.ule 16 = true → d ≠ 0 → d + bit b ≠ 0 := by
        intro d b
        unfold bit
        bv_decide
      rw [up]
      simpa [tailSize,quiet,bit] using safe _ (putBeat (atCycle x j) true) (bound r true j) was)
    exact still i ki
  have idle : Later x k (fun s => phase s = 0) := by
    have p := legal r k
    have casesP : ∀ u : BitVec 3, u.ule 5 = true →
        u = 0 ∨ u = 1 ∨ u = 2 ∨ u = 3 ∨ u = 4 ∨ u = 5 := by decide
    rcases casesP _ p with h|h|h|h|h|h
    · exact ⟨k,Nat.le_refl _,h⟩
    · exact False.elim (no (fromWait k h))
    · exact False.elim (no (fromAW k h))
    · exact False.elim (no ⟨k,Nat.le_refl _,by simpa [tx,sending,YosysLean.equalBits,phase] using h⟩)
    · obtain ⟨j,kj,_,e⟩ := waitB r f h
      exact ⟨j+2,by omega,(step r (j+1)).finish e⟩
    · exact ⟨k+1,by omega,(step r k).finish h⟩
  obtain ⟨i,ki,idle⟩ := idle
  obtain ⟨j,ij,start,prior⟩ := first (p := fun u => startW (atCycle x u) = true) (sched i idle (ne i ki))
  have held := untilFirst (fun u => phase (atCycle x u) = 0) idle ij (by
    intro u iu uj h
    simp [(step r u).idle h, prior u iu uj])
  have wait : phase (atCycle x (j+1)) = 1 := by rw [(step r j).idle held,start]; rfl
  obtain ⟨u,ju,act⟩ := fromWait _ wait
  exact no ⟨u,by omega,act⟩

theorem write_delivery (r : Run x) (f : WriteFair x) (sched : Scheduled x) (n : Nat) :
    Delivered x true n := by
  apply catchUp r
  intro i ne
  obtain ⟨j,ij,act⟩ := dispatch r f sched ne
  obtain ⟨u,ju,get⟩ := nextWrite r f act
  exact ⟨u,by omega,get⟩


/-- Identify the output handshake by its entire preceding history. Equal
payloads in adjacent beats cannot discharge one another's obligation. -/
def Arrives (x : Nat → State) (w : Bool) (k : Nat) :=
  ∃ j, k < j ∧ getBeat (atCycle x j) w = true ∧ output x w j = input x w k ∧
    outgoing (atCycle x j) w = incoming (atCycle x k) w

private theorem arrives (r : Run x) (put : putBeat (atCycle x k) w = true)
    (live : Delivered x w (k+1)) : Arrives x w k := by
  obtain ⟨u,ku,has⟩ := live
  have plus : input x w (k+1) = input x w k ++ [incoming (atCycle x k) w] := by
    simp [input, log, event, put]
  have inc : (input x w (k+1)).length = (input x w k).length + 1 := by simp [plus]
  have h : ∃ j, k ≤ j ∧ (input x w k).length < (output x w j).length :=
    ⟨u,by omega,by have := has.length_le; omega⟩
  obtain ⟨j,kj,more,prior⟩ := first h
  have atK : (output x w k).length ≤ (input x w k).length := by
    simp only [input,output,conservation r]
    omega
  cases j with
  | zero => have : k = 0 := by omega
            subst k; omega
  | succ j =>
    have le : k ≤ j := by
      by_cases e : k = j+1
      · subst k; omega
      omega
    have before := prior j le (by omega)
    cases take : getBeat (atCycle x j) w with
    | false =>
      have eq : output x w (j+1) = output x w j := by simp [output,log,event,take]
      rw [eq] at more
      omega
    | true =>
      have add : output x w (j+1) = output x w j ++ [outgoing (atCycle x j) w] := by
        simp [output,log,event,take]
      have size : (output x w j).length = (input x w k).length := by
        rw [add,List.length_append] at more
        simp only [List.length_cons,List.length_nil] at more
        omega
      have lt : k < j := by
        have cap := (transfer (r.step (j+1)) (r.active j) (bound r w j)).nonempty take
        have nz : (depth (atCycle x j) w).toNat ≠ 0 := fun hz => cap (BitVec.eq_of_toNat_eq hz)
        by_cases e : k = j
        · subst k
          have := conservation r w j
          simp only [output,input] at size
          omega
        omega
      have common : output x w (j+1) <+: input x w (j+1) := by
        unfold input
        rw [ordered_payloads r]
        exact List.prefix_append _ _
      have eq := (List.prefix_of_prefix_length_le common
        (grows x w putBeat incoming (Nat.succ_le_succ le))
        (by rw [add,inc,List.length_append,size]; simp)).eq_of_length
        (by rw [add,inc,List.length_append,size]; simp)
      change output x w (j+1) = input x w (k+1) at eq
      rw [add,plus] at eq
      have prev := congrArg List.dropLast eq
      have suffix := congrArg List.getLast? eq
      exact ⟨j,lt,take,by simpa using prev,by simpa using suffix⟩

theorem read_beat (r : Run x) (sink : Sink x false) (put : putBeat (atCycle x k) false = true) :
    Arrives x false k := arrives r put (read_delivery r sink _)

theorem write_beat (r : Run x) (f : WriteFair x) (sched : Scheduled x)
    (put : putBeat (atCycle x k) true = true) : Arrives x true k :=
  arrives r put (write_delivery r f sched _)

/-- The acknowledged burst is identified by the first WLAST at or after
this word's transfer. B is a response handshake, regardless of BRESP. -/
theorem write_acknowledged (r : Run x) (f : WriteFair x) (sched : Scheduled x)
    (put : putBeat (atCycle x k) true = true) :
    ∃ j l b, k < j ∧ j ≤ l ∧ l < b ∧ getBeat (atCycle x j) true = true ∧
      output x true j = input x true k ∧ outgoing (atCycle x j) true = incoming (atCycle x k) true ∧
      wEnd (atCycle x l) = true ∧ (∀ u, j ≤ u → u < l → wEnd (atCycle x u) ≠ true) ∧
      bs (atCycle x b) = true ∧ doneW (atCycle x (b+1)) = true := by
  obtain ⟨j,kj,get,history,payload⟩ := write_beat r f sched put
  obtain ⟨l,b,jl,lb,last,prior,ack,done⟩ := finishWrite r f (transmitting r get)
  exact ⟨j,l,b,kj,jl,lb,get,history,payload,last,prior,ack,done⟩

#print axioms read_start
#print axioms write_start
#print axioms read_beat
#print axioms write_acknowledged
end
end Dma
