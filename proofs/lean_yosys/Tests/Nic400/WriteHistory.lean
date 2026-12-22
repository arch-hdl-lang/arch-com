import WritePort

namespace Nic400.Write
noncomputable section
private abbrev Domain {A B : Type} (_ : A → B) := A
abbrev State := Domain Nic400SlavePort_t
abbrev active := «Nic400SlavePort_n rst»
abbrev Lane := BitVec 2
abbrev sample (x : Nat → State) (k : Nat) := x (k+1)

structure Stream (x : Nat → State) : Prop where
  reset : active (x 0) = false
  up : ∀ k, active (sample x k) = true
  step : ∀ k, Nic400SlavePort_t (x k) (x (k+1)) = true

def finish (s : State) (i : Lane) := w s i && lastW s i

def OneOwner (s : State) (event bus : State → Lane → Bool) :=
  bus s 0 = (event s 0 || (event s 1 || event s 2)) ∧
  (event s 0 = true → event s 1 = false ∧ event s 2 = false) ∧
  (event s 1 = true → event s 2 = false)

structure Rules (s t : State) (i : Lane) : Prop where
  inv : invariant t = true
  metadata : aw s i = true → sidebands s i = true
  shared : OneOwner s aw busAW ∧ OneOwner s w busW ∧ OneOwner s b busB
  start : aw s i = true → dataPhase s i = false ∧ respPhase s i = false
  beat : w s i = (dataPhase s i && (validW s i && readyW s i))
  response : b s i = (respPhase s i && (offeredB s i && readyB s i))
  dataNext : dataPhase t i = (aw s i || (dataPhase s i && !finish s i))
  respNext : respPhase t i = (finish s i || (respPhase s i && !b s i))
  locked : dataPhase s i = true → busAW s i = false
  address : aw s i = true → busAW s i = true ∧ masterAddr s i = slaveAddr s i ∧
    masterID s i = slaveID s i ∧ masterLen s i = slaveLen s i
  payload : w s i = true → busW s i = true ∧ masterData s i = slaveData s i ∧
    masterStrb s i = slaveStrb s i ∧ lastW s i = busLast s i
  reply : b s i = true → busB s i = true ∧ masterBID s i = slaveBID s i ∧
    masterResp s i = slaveResp s i

variable {x : Nat → State} {i : Lane} {k : Nat}

theorem initial (r : Stream x) (i : Lane) :
    invariant (sample x 0) = true ∧ dataPhase (sample x 0) i = false ∧
      respPhase (sample x 0) i = false := by
  have h := checked (x 0) (x 1) i
  have st := r.step 0
  have lo := r.reset
  have hi := r.up 0
  simp only [sample, active] at *
  simpa [st, lo, hi] using h

theorem Stream.rules (r : Stream x) (k : Nat) (i : Lane) :
    Rules (sample x k) (sample x (k+1)) i := by
  induction k using Nat.strongRecOn with
  | ind k ih =>
    have inv : invariant (sample x k) = true := by
      cases k with
      | zero => exact (initial r i).1
      | succ k => exact (ih k (by omega)).inv
    have h := checked (sample x k) (sample x (k+1)) i
    have st := r.step (k+1)
    have lo := r.up k
    have hi := r.up (k+1)
    simp only [sample, active] at *
    simp [st, lo, hi, inv, YosysLean.equalBool, YosysLean.equalBits] at h
    obtain ⟨base, ⟨start, beat, response, dn, rn, lock, addr, payload, reply⟩, attrs, shared⟩ := h
    exact ⟨base, attrs, shared, start, beat, response, by simpa [finish] using dn, rn, lock, addr, payload, reply⟩

def count (x : Nat → State) (i : Lane) (event : State → Lane → Bool) : Nat → Nat
  | 0 => 0
  | n+1 => count x i event n + (if event (sample x n) i then 1 else 0)

/-- The two differences are the exact numbers of unfinished data bursts
and outstanding responses. At most one can be nonzero on a lane. -/
theorem conservation (r : Stream x) (i : Lane) (n : Nat) :
    count x i aw n = count x i finish n + (if dataPhase (sample x n) i then 1 else 0) ∧
    count x i finish n = count x i b n + (if respPhase (sample x n) i then 1 else 0) ∧
    count x i aw n ≤ count x i b n + 1 := by
  induction n with
  | zero => simp [count, (initial r i).2.1, (initial r i).2.2]
  | succ k ih =>
    have u := r.rules k i
    have ha := u.start
    have hf : finish (sample x k) i = true → dataPhase (sample x k) i = true := by
      simp [finish, u.beat]
      grind
    have hb : b (sample x k) i = true → respPhase (sample x k) i = true := by
      simp [u.response]; grind
    simp only [count, u.dataNext, u.respNext]
    grind

/-- The W phase starts on the cycle after AW and ends on the accepted
WLAST. The response phase starts strictly after WLAST. -/
def Burst (x : Nat → State) (i : Lane) (a l : Nat) :=
  aw (sample x a) i = true ∧ a < l ∧ finish (sample x l) i = true ∧
  ∀ u, a < u → u ≤ l → dataPhase (sample x u) i = true

def AwaitB (x : Nat → State) (i : Lane) (l c : Nat) :=
  l < c ∧ ∀ u, l < u → u ≤ c → respPhase (sample x u) i = true

theorem data_origin (r : Stream x) (live : dataPhase (sample x k) i = true) :
    ∃ a, aw (sample x a) i = true ∧ a < k ∧
      ∀ u, a < u → u ≤ k → dataPhase (sample x u) i = true := by
  induction k with
  | zero => simp [(initial r i).2.1] at live
  | succ k ih =>
    rw [(r.rules k i).dataNext, Bool.or_eq_true] at live
    rcases live with start | held
    · refine ⟨k, start, by omega, fun u lo hi => ?_⟩
      have : u = k+1 := by omega
      rw [this, (r.rules k i).dataNext, start]; rfl
    · obtain ⟨a, h, lt, prev⟩ := ih (Bool.and_eq_true_iff.mp held).1
      refine ⟨a, h, by omega, fun u lo hi => ?_⟩
      by_cases e : u = k+1
      · rw [e, (r.rules k i).dataNext, held]; simp
      · exact prev u lo (by omega)

theorem response_origin (r : Stream x) (live : respPhase (sample x k) i = true) :
    ∃ a l, Burst x i a l ∧ AwaitB x i l k := by
  induction k with
  | zero => simp [(initial r i).2.2] at live
  | succ k ih =>
    rw [(r.rules k i).respNext, Bool.or_eq_true] at live
    rcases live with last | held
    · have d := last
      simp [finish, (r.rules k i).beat] at d
      obtain ⟨a, start, lt, prev⟩ := data_origin r d.1.1
      refine ⟨a, k, ⟨start, lt, last, prev⟩, by omega, fun u lo hi => ?_⟩
      have : u = k+1 := by omega
      rw [this, (r.rules k i).respNext, last]; rfl
    · obtain ⟨a, l, burst, lt, prev⟩ := ih (Bool.and_eq_true_iff.mp held).1
      refine ⟨a, l, burst, by omega, fun u lo hi => ?_⟩
      by_cases e : u = k+1
      · rw [e, (r.rules k i).respNext, held]; simp
      · exact prev u lo (by omega)

theorem w_provenance (r : Stream x) (beat : w (sample x k) i = true) :
    ∃ a, a < k ∧ aw (sample x a) i = true ∧
      masterID (sample x a) i = slaveID (sample x a) i ∧
      masterAddr (sample x a) i = slaveAddr (sample x a) i ∧
      masterLen (sample x a) i = slaveLen (sample x a) i ∧ sidebands (sample x a) i = true ∧
      (∀ u, a < u → u ≤ k → busAW (sample x u) i = false) ∧
      busW (sample x k) i = true ∧ masterData (sample x k) i = slaveData (sample x k) i ∧
      masterStrb (sample x k) i = slaveStrb (sample x k) i ∧
      lastW (sample x k) i = busLast (sample x k) i := by
  have h := beat
  rw [(r.rules k i).beat] at h
  obtain ⟨a, start, lt, prev⟩ := data_origin r (Bool.and_eq_true_iff.mp h).1
  obtain ⟨_, addr, id, len⟩ := (r.rules a i).address start
  exact ⟨a, lt, start, id, addr, len, (r.rules a i).metadata start, fun u lo hi =>
    (r.rules u i).locked (prev u lo hi), (r.rules k i).payload beat⟩

/-- The downstream slave is responsible for echoing AWID. This is an
interface assumption on BID, independent of what the port forwards. -/
def Echo (x : Nat → State) (i : Lane) : Prop :=
  ∀ a l c, Burst x i a l → AwaitB x i l c → offeredB (sample x c) i = true →
    slaveBID (sample x c) i = slaveID (sample x a) i

theorem b_provenance (r : Stream x) (echo : Echo x i) (done : b (sample x k) i = true) :
    ∃ a l, Burst x i a l ∧ AwaitB x i l k ∧ busB (sample x k) i = true ∧
      masterBID (sample x k) i = masterID (sample x a) i ∧
      masterResp (sample x k) i = slaveResp (sample x k) i := by
  have h := done
  simp [(r.rules k i).response] at h
  obtain ⟨a, l, burst, waitB⟩ := response_origin r h.1
  obtain ⟨sent, bid, resp⟩ := (r.rules k i).reply done
  exact ⟨a, l, burst, waitB, sent, bid.trans ((echo a l k burst waitB h.2.1).trans
    (r.rules a i |>.address burst.1).2.2.1.symm), resp⟩

theorem ordered (r : Stream x) {a l c : Nat} (burst : Burst x i a l) (waitB : AwaitB x i l c) :
    (∀ u, a < u → u ≤ l → busAW (sample x u) i = false) ∧
    (∀ u, a < u → u ≤ c → aw (sample x u) i = false) := by
  refine ⟨fun u lo hi => (r.rules u i).locked (burst.2.2.2 u lo hi), ?_⟩
  intro u lo hi
  cases h : aw (sample x u) i with
  | false => rfl
  | true =>
    obtain ⟨d, p⟩ := (r.rules u i).start h
    by_cases e : u ≤ l
    · simp [burst.2.2.2 u lo e] at d
    · simp [waitB.2 u (by omega) hi] at p

private theorem earliest (p : Nat → Prop) (ex : ∃ n, p n) :
    ∃ n, p n ∧ ∀ u, u < n → ¬p u := by
  obtain ⟨n, h⟩ := ex
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases prev : ∃ u, u < n ∧ p u
    · obtain ⟨u, lt, hu⟩ := prev
      exact ih u lt hu
    · exact ⟨n, h, fun u lt hu => prev ⟨u, lt, hu⟩⟩

-- Fairness concerns the input pins, never the resulting handshakes.
def finalOffer (s : State) (i : Lane) := validW s i && lastW s i

structure Fair (x : Nat → State) (i : Lane) : Prop where
  data : ∀ a, aw (sample x a) i = true → ∃ u, a < u ∧ finalOffer (sample x u) i = true
  response : ∀ l, finish (sample x l) i = true → ∃ u, l < u ∧ offeredB (sample x u) i = true
  wReady : ∀ u, ∃ v, u ≤ v ∧ readyW (sample x v) i = true
  bReady : ∀ u, ∃ v, u ≤ v ∧ readyB (sample x v) i = true
  holdW : ∀ u, dataPhase (sample x u) i = true → finalOffer (sample x u) i = true →
    readyW (sample x u) i = false → finalOffer (sample x (u+1)) i = true
  holdB : ∀ u, respPhase (sample x u) i = true → offeredB (sample x u) i = true →
    readyB (sample x u) i = false → offeredB (sample x (u+1)) i = true

private theorem service (live offer ready done : Nat → Bool) (a : Nat)
    (start : live (a+1) = true)
    (stay : ∀ u, live u = true → done u = false → live (u+1) = true)
    (fire : ∀ u, live u = true → offer u = true → ready u = true → done u = true)
    (present : ∃ u, a < u ∧ offer u = true)
    (fair : ∀ u, ∃ v, u ≤ v ∧ ready v = true)
    (hold : ∀ u, live u = true → offer u = true → ready u = false → offer (u+1) = true) :
    ∃ c, a < c ∧ done c = true ∧ ∀ u, a < u → u ≤ c → live u = true := by
  have persist : ∀ u, a < u → (∀ j, a < j → j < u → done j ≠ true) → live u = true := by
    intro u
    induction u with
    | zero => omega
    | succ u ih =>
      intro lt none
      by_cases e : u = a
      · subst u; exact start
      apply stay u (ih (by omega) (fun j lo hi => none j lo (by omega)))
      simpa using none u (by omega) (by omega)
  have ex : ∃ u, a < u ∧ done u = true := by
    refine Classical.byContradiction fun no => ?_
    have pending := fun u (lt : a < u) => persist u lt (fun j lo _ h => no ⟨j, lo, h⟩)
    obtain ⟨u, au, vld⟩ := present
    obtain ⟨v, uv, rdy⟩ := fair u
    have valid : ∀ k, u ≤ k → offer k = true := by
      intro k
      induction k with
      | zero =>
        intro h
        have : u = 0 := by omega
        subst u; exact vld
      | succ k ih =>
        intro h
        by_cases eq : u = k+1
        · rw [← eq]; exact vld
        have act := pending k (by omega)
        have o := ih (by omega)
        apply hold k act o
        cases hr : ready k with
        | false => rfl
        | true => exact False.elim (no ⟨k, by omega, fire k act o hr⟩)
    exact no ⟨v, by omega, fire v (pending v (by omega)) (valid v uv) rdy⟩
  obtain ⟨c, ⟨lt, h⟩, first⟩ := earliest _ ex
  exact ⟨c, lt, h, fun u lo hi => persist u lo (fun j aj ju f => first j (by omega) ⟨aj, f⟩)⟩

theorem eventual_delivery (r : Stream x) (fair : Fair x i) {a : Nat}
    (start : aw (sample x a) i = true) :
    ∃ l c, Burst x i a l ∧ AwaitB x i l c ∧ b (sample x c) i = true := by
  obtain ⟨l, al, last, activeW⟩ := service
    (fun k => dataPhase (sample x k) i) (fun k => finalOffer (sample x k) i)
    (fun k => readyW (sample x k) i) (fun k => finish (sample x k) i) a
    (by simp [(r.rules a i).dataNext, start])
    (fun u h e => by simp [(r.rules u i).dataNext, h, e])
    (fun u h v y => by
      simp [finalOffer] at v
      simp [finish, (r.rules u i).beat, h, v.1, v.2, y])
    (fair.data a start) fair.wReady fair.holdW
  obtain ⟨c, lc, done, activeB⟩ := service
    (fun k => respPhase (sample x k) i) (fun k => offeredB (sample x k) i)
    (fun k => readyB (sample x k) i) (fun k => b (sample x k) i) l
    (by simp [(r.rules l i).respNext, last])
    (fun u h e => by simp [(r.rules u i).respNext, h, e])
    (fun u h v y => by simp [(r.rules u i).response, h, v, y])
    (fair.response l last) fair.bReady fair.holdB
  exact ⟨l, c, ⟨start, al, last, activeW⟩, ⟨lc, activeB⟩, done⟩

/-- On each channel, every shared transfer has exactly one matching
lane transfer. Count all three physical lanes once. -/
theorem interface_counts (r : Stream x) (n : Nat) :
    let total := fun e => count x 0 e n + count x 1 e n + count x 2 e n
    count x 0 busAW n = total aw ∧ count x 0 busW n = total w ∧ count x 0 busB n = total b := by
  have sum : ∀ event bus, (∀ k, OneOwner (sample x k) event bus) →
      count x 0 bus n = count x 0 event n + count x 1 event n + count x 2 event n := by
    intro event bus unique
    induction n with
    | zero => rfl
    | succ n ih =>
      obtain ⟨matchesBus, ex0, ex1⟩ := unique n
      simp only [count, matchesBus]
      grind
  exact ⟨sum _ _ (fun k => (r.rules k 0).shared.1),
    sum _ _ (fun k => (r.rules k 0).shared.2.1),
    sum _ _ (fun k => (r.rules k 0).shared.2.2)⟩

/-- No two acceptances on a lane without an intervening response. -/
theorem serialized (r : Stream x) {a d : Nat} (lt : a < d)
    (first : aw (sample x a) i = true) (second : aw (sample x d) i = true) :
    ∃ c, a < c ∧ c < d ∧ b (sample x c) i = true := by
  refine Classical.byContradiction fun missing => ?_
  have live : ∀ k, a < k → k ≤ d →
      dataPhase (sample x k) i = true ∨ respPhase (sample x k) i = true := by
    intro k
    induction k with
    | zero => omega
    | succ k ih =>
      intro lo hi
      by_cases e : a = k
      · subst k; left; simp [(r.rules a i).dataNext, first]
      have prior := ih (by omega) (by omega)
      have noB : b (sample x k) i ≠ true := fun hb => missing ⟨k, by omega, by omega, hb⟩
      rw [(r.rules k i).dataNext, (r.rules k i).respNext]
      grind
  obtain ⟨hd, hp⟩ := (r.rules d i).start second
  have h := live d lt (by omega)
  simp [hd, hp] at h

/-- Compare the complete chronological sequence of W handshakes at
the three inputs against the one output. Stalls add no elements. -/
abbrev Payload := BitVec 32 × BitVec 4 × Bool
def inputBeat (s : State) (i : Lane) : Payload :=
  (masterData s i, masterStrb s i, lastW s i)
def outputBeat (s : State) : Payload :=
  («Nic400SlavePort_n s_w_data» s, «Nic400SlavePort_n s_w_strb» s, «Nic400SlavePort_n s_w_last» s)
def inputs (s : State) : List Payload :=
  let atLane := fun i => if w s i then [inputBeat s i] else []
  atLane 0 ++ atLane 1 ++ atLane 2
def outputs (s : State) : List Payload :=
  if busW s 0 then [outputBeat s] else []
def history (x : Nat → State) (beats : State → List Payload) : Nat → List Payload
  | 0 => []
  | n+1 => history x beats n ++ beats (sample x n)

theorem payload_history (r : Stream x) (n : Nat) :
    history x inputs n = history x outputs n := by
  induction n with
  | zero => rfl
  | succ k ih =>
    have same : ∀ i, w (sample x k) i = true → inputBeat (sample x k) i = outputBeat (sample x k) := by
      intro i transfer
      obtain ⟨_, data, strb, last⟩ := (r.rules k i).payload transfer
      unfold inputBeat
      rw [data, strb, last]
      rfl
    obtain ⟨bus, ex0, ex1⟩ := (r.rules k 0).shared.2.1
    simp only [history, ih, inputs, outputs, bus]
    cases h0 : w (sample x k) 0 with
    | true => simp only [(ex0 h0).1, (ex0 h0).2, same 0 h0] <;> simp
    | false =>
      cases h1 : w (sample x k) 1 with
      | true => simp only [ex1 h1, same 1 h1] <;> simp
      | false =>
        cases h2 : w (sample x k) 2 with
        | true => simp only [same 2 h2] <;> simp
        | false => simp

#print axioms payload_history
#print axioms interface_counts
#print axioms serialized
#print axioms conservation
#print axioms w_provenance
#print axioms b_provenance
#print axioms ordered
#print axioms eventual_delivery
end
end Nic400.Write
