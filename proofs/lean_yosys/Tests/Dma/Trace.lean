import Path

namespace Dma
noncomputable section
set_option maxRecDepth 65536
set_option maxHeartbeats 10000000
private abbrev Dom {A B : Type} (_ : A → B) := A
abbrev State := Dom AxiDmaTop_t
abbrev rst := «AxiDmaTop_n rst»
abbrev Word := BitVec 33
abbrev Index := BitVec 5
abbrev Fits (s : State) (w : Bool) := (depth s w).ule 16 = true
def bit (b : Bool) : Index := if b then 1 else 0
def num (b : Bool) : Nat := if b then 1 else 0
def tailSize (s : State) (w : Bool) := depth s w - bit (getBeat s w)

structure Transfer (s t : State) (w : Bool) : Prop where
  fits : Fits t w
  nonempty : getBeat s w = true → depth s w ≠ 0
  update : depth t w = tailSize s w + bit (putBeat s w)
  head : outValid s w = true → outgoing s w = slot s w 0
  retain : ∀ i : Index, i.ult (tailSize s w) = true →
    slot t w i = slot s w (i + bit (getBeat s w))
  append : putBeat s w = true → slot t w (tailSize s w) = incoming s w
  stall : outValid s w = true → outReady s w = false →
    outValid t w = true ∧ outgoing t w = outgoing s w ∧ (w = true → lastPin t w = lastPin s w)

variable {s t : State} {w : Bool}
theorem transfer (step : AxiDmaTop_t s t = true) (off : rst s = false)
    (bound : Fits s w) : Transfer s t w := by
  have law (i : Index) := checked s t w i
  unfold rst at off
  simp [step,off,YosysLean.equalBits,YosysLean.equalBool] at law
  obtain ⟨cap,ne,up,head,_,add,stall,_⟩ := (law 0).2 bound
  exact ⟨cap,ne,up,fun v => (head v).2.1,fun i => ((law i).2 bound).2.2.2.2.1,add,stall⟩

def queue (s : State) (w : Bool) : List Word :=
  List.ofFn fun i : Fin (depth s w).toNat => slot s w (BitVec.ofNat 5 i.val)

def event (b : Bool) (data : Word) : List Word := if b then [data] else []

private theorem arithmetic (d : Index) (p g : Bool) (cap : d.ule 16 = true)
    (ne : g = true → d ≠ 0) :
    (d - bit g).toNat + num g = d.toNat ∧
    (d - bit g + bit p).toNat = (d - bit g).toNat + num p := by
  have pos : g = true → d.toNat ≠ 0 := fun hg hz => ne hg (BitVec.eq_of_toNat_eq hz)
  cases p <;> cases g <;> simp [bit,num,BitVec.ule,BitVec.toNat_sub,BitVec.toNat_add] at * <;> omega

theorem move (h : Transfer s t w) (bound : Fits s w) :
    event (getBeat s w) (outgoing s w) ++ queue t w =
    queue s w ++ event (putBeat s w) (incoming s w) := by
  let n := tailSize s w
  let rest := List.ofFn fun i : Fin n.toNat => slot s w (BitVec.ofNat 5 i.val + bit (getBeat s w))
  have len := arithmetic (depth s w) (putBeat s w) (getBeat s w) bound h.nonempty
  change n.toNat + _ = _ ∧ (n + _).toNat = n.toNat + _ at len
  have old : event (getBeat s w) (outgoing s w) ++ rest = queue s w := by
    cases g : getBeat s w with
    | false =>
      have size : n.toNat = (depth s w).toNat := by simpa [g,num] using len.1
      simp only [event, Bool.false_eq_true, ite_false, List.nil_append]
      apply List.ext_getElem
      · simp [rest,queue,size]
      intro i hi hj
      simp [queue,rest,g,bit]
    | true =>
      have valid := (Bool.and_eq_true_iff.mp (show (outValid s w && outReady s w) = true from g)).1
      have size : (depth s w).toNat = n.toNat + 1 := by rw [← len.1,g]; rfl
      simp only [event, ite_true, List.singleton_append]
      apply List.ext_getElem
      · simp [rest,queue,size]
      intro i hi hj
      cases i with
      | zero => simpa [queue] using h.head valid
      | succ i => simp [rest,queue,g,bit,BitVec.ofNat_add]
  have newQ : queue t w = rest ++ event (putBeat s w) (incoming s w) := by
    have size : (depth t w).toNat = n.toNat + num (putBeat s w) := by rw [h.update]; exact len.2
    apply List.ext_getElem
    · simp [queue,size,rest,event,num]; split <;> simp
    intro i hi hj
    have bd : i < n.toNat + num (putBeat s w) := by simpa [queue,size] using hi
    by_cases lt : i < n.toNat
    · rw [List.getElem_append_left (by simpa [rest] using lt)]
      simp only [queue,rest,List.getElem_ofFn]
      apply h.retain
      change (BitVec.ofNat 5 i).ult n = true
      simp [BitVec.ult,BitVec.toNat_ofNat]; omega
    · have put : putBeat s w = true := by unfold num at bd; split at bd <;> simp_all only <;> omega
      have eq : i = n.toNat := by rw [put] at bd; unfold num at bd; simp at bd; omega
      rw [List.getElem_append_right (by simp [rest]; omega)]
      simp [queue,rest,event,put,eq]
      exact h.append put
  rw [newQ,← List.append_assoc,old]

-- x 0 is a sampled synchronous reset. Cycle zero is the first active state.
structure Run (x : Nat → State) : Prop where
  reset : rst (x 0) = true
  active : ∀ k, rst (x (k+1)) = false
  step : ∀ k, AxiDmaTop_t (x k) (x (k+1)) = true

variable {x : Nat → State}
abbrev atCycle (x : Nat → State) (k : Nat) := x (k+1)

theorem init (r : Run x) (w : Bool) :
    depth (x 1) w = 0 ∧ reading (x 1) w = false ∧ bWait (x 1) w = false ∧
      wInv (x 1) w = true ∧ sending (x 1) w = false ∧ leftW (x 1) w = 0 := by
  have h := checked (x 0) (x 1) w 0
  have reset := r.reset
  unfold rst at reset
  simp [r.step 0,reset,YosysLean.equalBits,YosysLean.equalBool] at h
  exact h.2

theorem bound (r : Run x) (w : Bool) (k : Nat) : Fits (atCycle x k) w := by
  induction k with
  | zero => unfold Fits atCycle; rw [(init r w).1]; decide
  | succ k ih => exact (transfer (r.step (k+1)) (r.active k) ih).fits

def log (x : Nat → State) (w : Bool) (fire : State → Bool → Bool)
    (data : State → Bool → Word) : Nat → List Word
  | 0 => []
  | n+1 => log x w fire data n ++ event (fire (atCycle x n) w) (data (atCycle x n) w)

/-- false = AXI R to stream, true = stream to AXI W. A read word includes
RLAST/TLAST. Pending data comes from the physical 16-slot ring. -/
theorem ordered_payloads (r : Run x) (w : Bool) (n : Nat) :
    log x w putBeat incoming n =
    log x w getBeat outgoing n ++ queue (atCycle x n) w := by
  induction n with
  | zero => simp [log,queue,atCycle,(init r w).1]
  | succ k ih =>
    have cap := bound r w k
    have one := move (transfer (r.step (k+1)) (r.active k) cap) cap
    simp only [log,ih,List.append_assoc,atCycle] at *
    rw [one]

theorem conservation (r : Run x) (w : Bool) (n : Nat) :
    (log x w putBeat incoming n).length =
      (log x w getBeat outgoing n).length + (depth (atCycle x n) w).toNat := by
  rw [ordered_payloads r]
  simp [queue]

def wEnd (s : State) := getBeat s true && lastPin s true
structure Balance (s t : State) : Prop where
  inv : wInv t true = true
  rd : num (reading s false) + num (ar s false) =
    num (reading t false) + num (endR s false)
  wr : num (sending s true) + num (aw s true) =
    num (sending t true) + num (wEnd s)
  resp : num (bWait s true) + num (wEnd s) =
    num (bWait t true) + num (bFire s true)
  beats : (leftW s true).toNat + (requested s true).toNat =
    (leftW t true).toNat + num (getBeat s true)
  last : getBeat s true = true → lastPin s true = (leftW s true == 1)

private theorem balanceBit (p a b q : Bool) (next : q = (a || p && !b))
    (open_ : a = true → p = false) (close : b = true → p = true) :
    num p + num a = num q + num b := by
  cases p <;> cases a <;> cases b <;> simp_all [num]

private theorem noWrap (left req next : BitVec 9) (get issue busy : Bool)
    (endBound : next.ule 256 = true)
    (l : (left == 0) = !busy) (a : (req == 0) = !issue)
    (exclusive : issue = true → busy = false)
    (sum : left + req = next + if get then 1 else 0) :
    left.toNat + req.toNat = next.toNat + num get := by
  have small : left.toNat + req.toNat < 512 := by
    cases hi : issue with
    | false =>
      have hz : req = 0 := by simpa [hi] using a
      rw [hz]; simp; omega
    | true =>
      have hz : left = 0 := by simpa [exclusive hi] using l
      rw [hz]; simp; omega
  have e := congrArg BitVec.toNat sum
  have en : next.toNat ≤ 256 := by simpa [BitVec.ule] using endBound
  cases get <;> simp [BitVec.toNat_add,num] at e ⊢ <;> omega

theorem balance (step : AxiDmaTop_t s t = true) (off : rst s = false)
    (cap : ∀ w, Fits s w) (inv : wInv s true = true) : Balance s t := by
  have law (w : Bool) := checked s t w 0
  unfold rst at off
  simp [step,off,YosysLean.equalBits,YosysLean.equalBool] at law
  obtain ⟨_,_,_,_,_,_,_,_,_,read⟩ := (law.1).2 (cap false)
  obtain ⟨_,_,_,_,_,_,_,_,_,write⟩ := (law.2).2 (cap true)
  obtain ⟨rd,openR,closeR⟩ := read
  obtain ⟨next,capT,capReq,l,a,sum,wr,last,openW,b,closeB,noB,_⟩ := write inv
  have closeW : wEnd s = true → sending s true = true := by
    intro h
    have g := (Bool.and_eq_true_iff.mp h).1
    have valid := (Bool.and_eq_true_iff.mp (show (outValid s true && outReady s true) = true from g)).1
    obtain ⟨_,_,_,_,_,_,_,v,_⟩ := (law.2).2 (cap true)
    rw [v] at valid
    simpa using (Bool.and_eq_true_iff.mp valid).2
  refine ⟨next, balanceBit _ _ _ _ rd openR closeR,
    balanceBit _ _ _ _ ?_ openW closeW,
    balanceBit _ _ _ _ b (fun h => noB (Bool.and_eq_true_iff.mp h).1) closeB,
    noWrap _ _ _ _ _ _ capT l a openW sum,last⟩
  simpa [wEnd] using wr

def total (x : Nat → State) (f : State → Nat) : Nat → Nat
  | 0 => 0
  | k+1 => total x f k + f (atCycle x k)

def count (x : Nat → State) (f : State → Bool) := total x (fun s => num (f s))
def ars (s : State) := ar s false
def rlasts (s : State) := endR s false
def aws (s : State) := aw s true
def bs (s : State) := bFire s true
def wordsW (s : State) := (requested s true).toNat

theorem cycle_balance (r : Run x) (k : Nat) : Balance (atCycle x k) (atCycle x (k+1)) := by
  induction k with
  | zero => exact balance (r.step 1) (r.active 0) (fun w => bound r w 0) (init r true).2.2.2.1
  | succ k ih => exact balance (r.step (k+2)) (r.active (k+1)) (fun w => bound r w (k+1)) ih.inv

/-- Number of requests in each phase and number of committed write words.
All totals are unbounded natural numbers, including across counter wrap. -/
theorem transactions (r : Run x) (n : Nat) :
    count x ars n = count x rlasts n + num (reading (atCycle x n) false) ∧
    count x aws n = count x wEnd n + num (sending (atCycle x n) true) ∧
    count x wEnd n = count x bs n + num (bWait (atCycle x n) true) ∧
    total x wordsW n = (log x true getBeat outgoing n).length + (leftW (atCycle x n) true).toNat := by
  induction n with
  | zero =>
    obtain ⟨_,_,b,_,send,left⟩ := init r true
    simp [count,total,log,atCycle,(init r false).2.1,b,send,left,num]
  | succ k ih =>
    obtain ⟨_,rd,wr,resp,beats,_⟩ := cycle_balance r k
    have len (b : Bool) (d : Word) : (event b d).length = num b := by cases b <;> rfl
    simp only [count,total,log,List.length_append,len,wordsW,ars,rlasts,aws,bs] at ih ⊢
    omega

theorem stall_stability (r : Run x) (w : Bool) (k : Nat)
    (valid : outValid (atCycle x k) w = true) (stall : outReady (atCycle x k) w = false) :
    outValid (atCycle x (k+1)) w = true ∧
    outgoing (atCycle x (k+1)) w = outgoing (atCycle x k) w ∧
    (w = true → lastPin (atCycle x (k+1)) w = lastPin (atCycle x k) w) :=
  (transfer (r.step (k+1)) (r.active k) (bound r w k)).stall valid stall

theorem drained (r : Run x) (w : Bool) (n : Nat) (empty : depth (atCycle x n) w = 0) :
    log x w putBeat incoming n = log x w getBeat outgoing n := by
  rw [ordered_payloads r]
  simp [queue,empty]

-- Read replies are supplied externally. A compliant responder consumes
-- one credit per handshake, asserting LAST exactly on the final credit.
def wordsR (s : State) :=
  if ars s then («AxiDmaTop_n m_axi_mm2s_ar_len» s).toNat + 1 else 0

structure ReadContract (x : Nat → State) (credit : Nat → Nat) : Prop where
  empty : credit 0 = 0
  step : ∀ k, let s := atCycle x k
    credit (k+1) = credit k + wordsR s - num (putBeat s false)
  valid : ∀ k, putBeat (atCycle x k) false = true →
    0 < credit k ∧ (rlasts (atCycle x k) = true ↔ credit k = 1)

theorem read_lengths (r : Run x) {credit : Nat → Nat} (h : ReadContract x credit) (n : Nat) :
    total x wordsR n = (log x false getBeat outgoing n).length +
      (depth (atCycle x n) false).toNat + credit n := by
  rw [← conservation r]
  induction n with
  | zero => simp [total,log,h.empty]
  | succ k ih =>
    have v := h.valid k
    have up := h.step k
    simp only [total,log,List.length_append]
    cases b : putBeat (atCycle x k) false with
    | false => simp [b,num] at up; simp [event]; omega
    | true =>
      have pos := (v b).1
      simp [b,num] at up
      simp [event]; omega

def markers (words : List Word) := (words.filter (fun x => x.getLsbD 32)).length

theorem read_transactions (r : Run x) (n : Nat) :
    count x ars n = markers (log x false getBeat outgoing n) +
      markers (queue (atCycle x n) false) + num (reading (atCycle x n) false) := by
  have packet : count x rlasts n = markers (log x false putBeat incoming n) := by
    induction n with
    | zero => rfl
    | succ k ih =>
      have mark : (incoming (atCycle x k) false).getLsbD 32 =
          «AxiDmaTop_n m_axi_mm2s_r_last» (atCycle x k) := by
        simp only [incoming]
        bv_decide
      simp at mark
      simp only [count,total,log,markers,List.filter_append,List.length_append] at ih ⊢
      rw [ih]
      congr 1
      simp only [rlasts,endR]
      cases b : putBeat (atCycle x k) false <;>
        cases l : «AxiDmaTop_n m_axi_mm2s_r_last» (atCycle x k) <;> simp [event,num,mark,l]
  rw [(transactions r n).1,packet,ordered_payloads r]
  simp [markers,List.filter_append]

#print axioms ordered_payloads
#print axioms transactions
#print axioms read_lengths
#print axioms read_transactions
#print axioms stall_stability
end
end Dma
