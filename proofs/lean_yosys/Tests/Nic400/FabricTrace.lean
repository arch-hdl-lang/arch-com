import Fabric
namespace Nic400.Fabric
noncomputable section
set_option maxRecDepth 32768
set_option maxHeartbeats 6000000
private abbrev Dom {A B : Type} (_ : A → B) := A
abbrev State := Dom Nic400Fabric_t
abbrev up := «Nic400Fabric_n rst»
abbrev M := BitVec 2
abbrev D := BitVec 3
abbrev ID := BitVec 3
abbrev Legal (m : M) := BitVec.ult m 3 = true
abbrev Valid (d : D) := BitVec.ule d 4 = true

structure Stream (x : Nat → State) : Prop where
  reset : up (x 0) = false
  active : ∀ k, up (x (k+1)) = true
  step : ∀ k, Nic400Fabric_t (x k) (x (k+1)) = true
abbrev atCycle (x : Nat → State) (k : Nat) := x (k+1)
variable {x : Nat → State} {m : M} {id : ID} {d : D} {wr : Bool} {k : Nat}

theorem initial (r : Stream x) (hm : Legal m) (hd : Valid d) (id : ID) (wr : Bool) :
    invariant (x 1) = true ∧ busy (x 1) m id d wr = false ∧ dataPhase (x 1) m id d wr = false ∧
    bPhase (x 1) m id d wr = false ∧ (d = 4 → localPending (x 1) m id d wr = false) := by
  have h := checked (x 0) (x 1) m id d wr
  have lo := r.reset
  have hi := r.active 0
  simp only [Legal,Valid,up] at *
  simp [r.step 0,lo,hi,YosysLean.equalBits] at h
  have h := h hm hd
  exact ⟨h.1,h.2.2⟩

structure WLaw (s t : State) (m : M) (id : ID) (d : D) : Prop where
  next : dataPhase t m id d true = (startW s m id d true ||
    (dataPhase s m id d true && !finishW s m id d true))
  resp : bPhase t m id d true = ((dataPhase s m id d true && finishW s m id d true) ||
    (bPhase s m id d true && !doneB s m id d true))
  forward : dataPhase s m id d true = true →
    issue s m id d true = false ∧ wBeat s m id d true = (wValid s m id d true && wReady s m id d true) ∧
    wSent s m id d true = wBeat s m id d true ∧ (wBeat s m id d true = true → wOK s m id d true = true)
  response : taken s m id d true = true → bPhase s m id d true = true
  starts : dispatch s m id d true = true → startW s m id d true = true
  owner : wBeat s m id d true = true → dataPhase s m id 0 true = true ∨ dataPhase s m id 1 true = true ∨
    dataPhase s m id 2 true = true ∨ dataPhase s m id 3 true = true ∨ dataPhase s m id 4 true = true
  exclude : dataPhase s m id d true = true → startW s m id d true = false

structure DefaultLaw (s t : State) (m : M) (id : ID) (d : D) (wr : Bool) : Prop where
  update : localPending t m id d wr = (dispatch s m id d wr ||
    (localPending s m id d wr && !(taken s m id d wr && lastS s m id d wr)))
  legal : taken s m id d wr = true → localPending s m id d wr = true
  read : wr = false → dispatch s m id d wr = true → offered t m id d wr = true
  store : wr = true → dispatch s m id d wr = true → stored t m id d wr = true
  readyLocal : wr = true → dataPhase s m id d wr = true → wReady s m id d wr = true
  keep : wr = true → dataPhase s m id d wr = true → stored s m id d wr = true → stored t m id d wr = true
  write : wr = true → bPhase s m id d wr = true → stored s m id d wr = true →
    offered s m id d wr = true ∧ (doneB s m id d wr = true → taken s m id d wr = true) ∧
    (doneB s m id d wr = false → stored t m id d wr = true)
  stall : offered s m id d wr = true → taken s m id d wr = false → offered t m id d wr = true ∧
    (wr = false → remaining t m id d wr = remaining s m id d wr)
  decrease : wr = false → taken s m id d wr = true → lastS s m id d wr = false →
    offered t m id d wr = true ∧ (remaining t m id d wr).toNat < (remaining s m id d wr).toNat

structure Law (s t : State) (m : M) (id : ID) (d : D) (wr : Bool) : Prop where
  inv : invariant t = true
  block : busy s m id d wr = true → issue s m id d wr = false
  update : busy t m id d wr = (issue s m id d wr || (busy s m id d wr && !retired s m id d wr))
  route : dispatch s m id d wr = true ↔ issue s m id d wr = true ∧ dest s m id d wr = d
  addr : dispatch s m id d wr = true → addrOK s m id d wr = true
  originExists : received s m id d wr = true → ∃ j, Valid j ∧ taken s m id j wr = true
  pass : taken s m id d wr = true → received s m id d wr = true ∧
    lastM s m id d wr = lastS s m id d wr ∧ payloadOK s m id d wr = true ∧ another s m id d wr = false
  unique : taken s m id d wr = true → origin s m id d wr = d
  accept : doneB s m id d wr = true → offered s m id d wr = true → taken s m id d wr = true
  serve : offered s m id d wr = true → ready s m id d wr = true → competing s m id d wr = false →
    (wr = false ∨ bPhase s m id d wr = true) → taken s m id d wr = true
  write : wr = true → WLaw s t m id d
  localCase : d = 4 → DefaultLaw s t m id d wr

theorem Stream.law (r : Stream x) (hm : Legal m) (hd : Valid d) (k : Nat) (id : ID) (wr : Bool) :
    Law (atCycle x k) (atCycle x (k+1)) m id d wr := by
  induction k using Nat.strongRecOn with
  | ind k ih =>
    have inv : invariant (atCycle x k) = true := by
      cases k with
      | zero => exact (initial r hm hd id wr).1
      | succ k => exact (ih k (by omega)).inv
    have h := checked (atCycle x k) (atCycle x (k+1)) m id d wr
    have lo := r.active k
    have hi := r.active (k+1)
    simp only [Legal, Valid, up, atCycle] at *
    simp [r.step (k+1),lo,hi,inv,YosysLean.equalBits,YosysLean.equalBool] at h
    obtain ⟨base, block, update, route, addr, recv, pass, unique, accept, serve, write, _, localH⟩ := h hm hd
    refine ⟨base,block,by simpa using update,by simp [route],addr,?_,pass,unique,accept,serve,?_,?_⟩
    · intro valid
      rw [recv] at valid
      simp only [Bool.or_eq_true] at valid
      rcases valid with h|h|h|h|h
      · exact ⟨0, by decide, h⟩
      · exact ⟨1, by decide, h⟩
      · exact ⟨2, by decide, h⟩
      · exact ⟨3, by decide, h⟩
      · exact ⟨4, by decide, h⟩
    · intro e
      subst wr
      obtain ⟨next,resp,fwd,own,b,start,excl,_⟩ := write rfl
      refine ⟨next,resp,fwd,b,start,?_,excl⟩
      intro beat
      by_cases h0 : dataPhase (x (k+1)) m id 0 true = true
      · exact .inl h0
      right
      by_cases h1 : dataPhase (x (k+1)) m id 1 true = true
      · exact .inl h1
      right
      by_cases h2 : dataPhase (x (k+1)) m id 2 true = true
      · exact .inl h2
      right
      by_cases h3 : dataPhase (x (k+1)) m id 3 true = true
      · exact .inl h3
      right
      exact own beat (by simpa using h0) (by simpa using h1) (by simpa using h2) (by simpa using h3)
    · intro e
      obtain ⟨pending,legal,rd,store,ry,keep,b,stall,dec⟩ := localH e
      exact ⟨by simpa using pending,legal,rd,store,ry,keep,b,stall,by simpa [BitVec.ult] using dec⟩

theorem dest_valid (s : State) (m : M) (id : ID) (wr : Bool) : Valid (dest s m id 0 wr) := by
  unfold dest Valid
  bv_decide

/-- A key fixes one direction, master, and original (unprefixed) ID. -/
structure Key where
  master : M
  id : ID
  write : Bool
  valid : Legal master

abbrev Event := State → M → ID → D → Bool → Bool
def ev (x : Nat → State) (q : Key) (f : Event) (k : Nat) (d : D := 0) :=
  f (atCycle x k) q.master q.id d q.write
def target (x : Nat → State) (q : Key) (k : Nat) :=
  dest (atCycle x k) q.master q.id 0 q.write

def Finished (x : Nat → State) (q : Key) (k : Nat) (d : D) :=
  ev x q taken k d = true ∧ ev x q lastS k d = true

def OpenAt (x : Nat → State) (q : Key) (d : D) (k : Nat) :=
  ∃ a, a < k ∧ ev x q dispatch a d = true ∧ ∀ u, a < u → u < k → ¬ Finished x q u d

/-- External targets can return only beats of their own earlier dispatches.
This is a per-slave assumption, with no premise on master-side delivery. -/
def LegalSources (x : Nat → State) (q : Key) :=
  ∀ k d, Valid d → d ≠ 4 → ev x q taken k d = true → OpenAt x q d k

def Pending (x : Nat → State) (q : Key) (a k : Nat) :=
  a < k ∧ ev x q issue a = true ∧ ∀ u, a < u → u < k → ev x q retired u ≠ true

variable {q : Key} {a b : Nat}
theorem Key.law (q : Key) (r : Stream x) (k : Nat) (hd : Valid d) :
    Law (atCycle x k) (atCycle x (k+1)) q.master q.id d q.write :=
  r.law q.valid hd k q.id q.write

theorem route_iff (r : Stream x) (hd : Valid d) :
    ev x q dispatch k d = true ↔ ev x q issue k = true ∧ target x q k = d :=
  (q.law r k hd).route

theorem route (r : Stream x) (start : ev x q issue a = true) :
    ev x q dispatch a (target x q a) = true ∧ ev x q addrOK a (target x q a) = true := by
  have hd : Valid (target x q a) := dest_valid _ _ _ _
  have sent := (route_iff r hd).mpr ⟨start,rfl⟩
  exact ⟨sent,(q.law r a hd).addr sent⟩

theorem retire_iff : ev x q retired k = true ↔
    ev x q received k = true ∧ ev x q lastM k = true := by
  simp [ev,retired]

theorem default_origin (r : Stream x) (live : ev x q localPending k 4 = true) :
    OpenAt x q 4 k := by
  induction k with
  | zero =>
    have h := (initial r q.valid (by decide : Valid 4) q.id q.write).2.2.2.2 rfl
    exact False.elim (Bool.noConfusion (h.symm.trans live))
  | succ k ih =>
    have rules := (q.law r k (by decide : Valid 4)).localCase rfl
    unfold ev at live
    rw [rules.update, Bool.or_eq_true] at live
    rcases live with now | kept
    · exact ⟨k,by omega,now, fun u _ _ => by omega⟩
    · obtain ⟨prev, cont⟩ := Bool.and_eq_true_iff.mp kept
      obtain ⟨a,lt,h,none⟩ := ih prev
      refine ⟨a,by omega,h,fun u lo hi done => ?_⟩
      by_cases e : u = k
      · subst u
        unfold Finished ev at done
        rw [done.1,done.2] at cont; contradiction
      · exact none u lo (by omega) done

theorem pending_busy (r : Stream x) (p : Pending x q a k) : ev x q busy k = true := by
  induction k with
  | zero => exact False.elim (Nat.not_lt_zero a p.1)
  | succ k ih =>
    obtain ⟨lt,h,none⟩ := p
    have law := q.law r k (by decide : Valid 0)
    unfold ev
    rw [law.update]
    by_cases e : a = k
    · subst a
      exact Bool.or_eq_true_iff.mpr (Or.inl h)
    · have prev := ih ⟨by omega,h,fun u lo hi => none u lo (by omega)⟩
      have n := none k (by omega) (by omega)
      unfold ev at prev n
      exact Bool.or_eq_true_iff.mpr (Or.inr (Bool.and_eq_true_iff.mpr ⟨prev,by simpa using n⟩))

theorem serialized (r : Stream x) (ab : a < b) (i : ev x q issue a = true)
    (j : ev x q issue b = true) : ∃ u, a < u ∧ u < b ∧ ev x q retired u = true := by
  refine Classical.byContradiction fun no => ?_
  have p : Pending x q a b := ⟨ab,i,fun u lo hi h => no ⟨u,lo,hi,h⟩⟩
  have h := (q.law r b (by decide : Valid 0)).block (pending_busy r p)
  exact Bool.noConfusion (h.symm.trans j)

theorem pending_unique (r : Stream x) (p : Pending x q a k) (t : Pending x q b k) : a = b := by
  have no : ∀ i j, Pending x q i k → Pending x q j k → i < j → False := by
    intro i j u v lt
    obtain ⟨c,lo,hi,h⟩ := serialized r lt u.2.1 v.2.1
    exact u.2.2 c lo (Nat.lt_trans hi v.1) h
  have h : ¬ a < b := no a b p t
  have g : ¬ b < a := no b a t p
  omega

private theorem earliest (p : Nat → Prop) (ex : ∃ n, p n) :
    ∃ n, p n ∧ ∀ u, u < n → ¬p u := by
  obtain ⟨n,h⟩ := ex
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases prev : ∃ u, u < n ∧ p u
    · obtain ⟨u,lt,hu⟩ := prev
      exact ih u lt hu
    · exact ⟨n,h,fun u lt hu => prev ⟨u,lt,hu⟩⟩

theorem provenance (r : Stream x) (legal : LegalSources x q)
    (recv : ev x q received k = true) :
    ∃ a d, Pending x q a k ∧ Valid d ∧ target x q a = d ∧ ev x q dispatch a d = true ∧
      ev x q taken k d = true ∧ ev x q payloadOK k d = true ∧ ev x q another k d = false ∧
      ev x q lastM k = ev x q lastS k d := by
  induction k using Nat.strongRecOn with
  | ind k ih =>
    obtain ⟨d,hd,take⟩ := (q.law r k (by decide : Valid 0)).originExists recv
    have law := q.law r k hd
    obtain ⟨_,last,payload,unique⟩ := law.pass take
    have src : OpenAt x q d k := by
      by_cases e : d = 4
      · subst d; exact default_origin r ((law.localCase rfl).legal take)
      · exact legal k d hd e take
    obtain ⟨a,ak,sent,live⟩ := src
    obtain ⟨start,toD⟩ := (route_iff r hd).mp sent
    refine ⟨a,d,⟨ak,start,?_⟩,hd,toD,sent,take,payload,unique,last⟩
    intro c ac ck done
    obtain ⟨u,⟨au,ended⟩,first⟩ := earliest (fun u => a < u ∧ ev x q retired u = true) ⟨c,ac,done⟩
    have uk : u < k := by
      have h : ¬ c < u := fun cu => first c cu ⟨ac,done⟩
      omega
    obtain ⟨valid,fin⟩ := retire_iff.mp ended
    obtain ⟨b,j,p,_,toJ,_,transfer,_,_,f⟩ := ih u uk valid
    have same := pending_unique r p (show Pending x q a u from
      ⟨au,start,fun v av vu e => first v vu ⟨av,e⟩⟩)
    subst b
    rw [toJ.symm,toD] at transfer f
    exact live u au uk ⟨transfer,f.symm.trans fin⟩

def count (x : Nat → State) (q : Key) (f : Event) : Nat → Nat
  | 0 => 0
  | n+1 => count x q f n + (if ev x q f n then 1 else 0)

theorem conservation (r : Stream x) (legal : LegalSources x q) (n : Nat) :
    count x q issue n = count x q retired n + (if ev x q busy n then 1 else 0) := by
  induction n with
  | zero =>
    have empty : ev x q busy 0 = false := (initial r q.valid (by decide : Valid 0) q.id q.write).2.1
    simp only [count,empty]; rfl
  | succ k ih =>
    have law := q.law r k (by decide : Valid 0)
    have block : ev x q busy k = true → ev x q issue k = false := law.block
    have update : ev x q busy (k+1) = (ev x q issue k || (ev x q busy k && !ev x q retired k)) := law.update
    have valid : ev x q retired k = true → ev x q busy k = true := by
      intro done
      obtain ⟨_,_,p,_⟩ := provenance r legal (retire_iff.mp done).1
      exact pending_busy r p
    simp only [count,update]
    grind

/-- A write interval includes every W beat after AW through accepted WLAST. -/
def Burst (x : Nat → State) (q : Key) (d : D) (a l : Nat) :=
  ev x q dispatch a d = true ∧ a < l ∧ ev x q finishW l d = true ∧
    ∀ u, a < u → u ≤ l → ev x q dataPhase u d = true

theorem data_origin (r : Stream x) (hd : Valid d) (w : q.write = true)
    (live : ev x q dataPhase k d = true) :
    ∃ a, a < k ∧ ev x q startW a d = true ∧
      ∀ u, a < u → u ≤ k → ev x q dataPhase u d = true := by
  induction k with
  | zero =>
    have empty : ev x q dataPhase 0 d = false := (initial r q.valid hd q.id q.write).2.2.1
    exact False.elim (Bool.noConfusion (empty.symm.trans live))
  | succ k ih =>
    have next : ev x q dataPhase (k+1) d = (ev x q startW k d ||
        (ev x q dataPhase k d && !ev x q finishW k d)) := by
      unfold ev; rw [w]; exact ((q.law r k hd).write w).next
    have h := live
    rw [next, Bool.or_eq_true] at h
    rcases h with start | held
    · refine ⟨k, by omega, start, fun u lo hi => ?_⟩
      have : u = k+1 := by omega
      exact this.symm ▸ live
    · obtain ⟨a,ak,start,prev⟩ := ih (Bool.and_eq_true_iff.mp held).1
      refine ⟨a, by omega,start,fun u lo hi => ?_⟩
      by_cases e : u = k+1
      · rw [e]; exact live
      · exact prev u lo (by omega)

theorem write_payload (r : Stream x) (hd : Valid d) (w : q.write = true)
    (live : ev x q dataPhase k d = true) (beat : ev x q wBeat k d = true) :
    ev x q wSent k d = true ∧ ev x q wOK k d = true ∧
    ∃ a, a < k ∧ ev x q startW a d = true ∧
      ∀ u, a < u → u ≤ k → ev x q startW u d = false := by
  obtain ⟨a,ak,start,prev⟩ := data_origin r hd w live
  have f := (q.law r k hd).write w
  unfold ev at live beat
  rw [w] at live beat
  obtain ⟨_,_,sent,payload⟩ := f.forward live
  refine ⟨?_,?_,a,ak,start,?_⟩
  · unfold ev; rw [w]; exact sent.trans beat
  · unfold ev; rw [w]; exact payload beat
  intro u lo hi
  have h := prev u lo hi
  unfold ev at h ⊢
  rw [w] at h ⊢
  exact ((q.law r u hd).write w).exclude h

-- The master uses priority return arbitration. Readiness alone does not
-- exclude starvation by a stream of higher priority responses.
structure Fair (x : Nat → State) (q : Key) : Prop where
  gap : ∀ d, Valid d → ∀ n, ∃ k, n ≤ k ∧ ev x q ready k d = true ∧ ev x q competing k d = false
  read : q.write = false → ∀ d, Valid d → d ≠ 4 → ∀ a, ev x q dispatch a d = true →
    ∃ u, a < u ∧ ev x q offered u d = true ∧ ev x q lastS u d = true
  holdRead : q.write = false → ∀ d, Valid d → d ≠ 4 → ∀ u, ev x q offered u d = true →
    ev x q lastS u d = true → ev x q taken u d = false →
    ev x q offered (u+1) d = true ∧ ev x q lastS (u+1) d = true
  finalData : q.write = true → ∀ d, Valid d → ∀ a, ev x q dispatch a d = true →
    ∃ u, a < u ∧ ev x q wValid u d = true ∧ ev x q wLast u d = true
  sink : q.write = true → ∀ d, Valid d → d ≠ 4 → ∀ u, ∃ v, u ≤ v ∧ ev x q wReady v d = true
  holdData : q.write = true → ∀ d, Valid d → ∀ u, ev x q dataPhase u d = true →
    ev x q wValid u d = true → ev x q wLast u d = true → ev x q wReady u d = false →
    ev x q wValid (u+1) d = true ∧ ev x q wLast (u+1) d = true
  reply : q.write = true → ∀ d, Valid d → d ≠ 4 → ∀ a l, Burst x q d a l →
    ∃ u, l < u ∧ ev x q offered u d = true
  holdReply : q.write = true → ∀ d, Valid d → d ≠ 4 → ∀ u, ev x q offered u d = true →
    ev x q taken u d = false → ev x q offered (u+1) d = true

/-- External slaves echo the outstanding ID when accepting a B transfer
for the master. There is one write per master/slave pair at a time. -/
def Echo (x : Nat → State) (q : Key) :=
  q.write = true → ∀ d, Valid d → d ≠ 4 → ∀ a l, Burst x q d a l →
    ∀ k, l < k → (∀ u, l < u → u < k → ev x q doneB u d = false) →
      ev x q doneB k d = true → ev x q offered k d = true

private theorem persist (p : Nat → Prop) {a : Nat} (start : p a)
    (step : ∀ k, a ≤ k → p k → p (k+1)) : ∀ u, a ≤ u → p u := by
  intro u
  induction u with
  | zero =>
    intro lo
    have : a = 0 := by omega
    rw [← this]; exact start
  | succ u ih =>
    intro lo
    by_cases eq : u+1 = a
    · rw [eq]; exact start
    · exact step u (by omega) (ih (by omega))

theorem external_read (r : Stream x) (f : Fair x q) (rd : q.write = false)
    (hd : Valid d) (ext : d ≠ 4) (sent : ev x q dispatch a d = true) :
    ∃ u, a < u ∧ Finished x q u d := by
  obtain ⟨n,an,start,last⟩ := f.read rd d hd ext a sent
  obtain ⟨k,nk,readyM,solo⟩ := f.gap d hd n
  refine Classical.byContradiction fun no => ?_
  have pending := persist (fun u => ev x q offered u d = true ∧ ev x q lastS u d = true)
    (a := n) ⟨start,last⟩ (by
      intro u nu h
      apply f.holdRead rd d hd ext u h.1 h.2
      cases hv : ev x q taken u d with
      | false => rfl
      | true => exact False.elim (no ⟨u,by omega,hv,h.2⟩))
  obtain ⟨v,fin⟩ := pending k nk
  exact no ⟨k,by omega,(q.law r k hd).serve v readyM solo (.inl rd),fin⟩

def rank (x : Nat → State) (q : Key) (k : Nat) :=
  (remaining (atCycle x k) q.master q.id 4 q.write).toNat

/-- No slave fairness premise for DECERR. A stall preserves the rank,
and accepting a non-final beat strictly decreases it. -/
theorem default_read (r : Stream x) (f : Fair x q) (rd : q.write = false)
    (valid : ev x q offered k 4 = true) : ∃ u, k ≤ u ∧ Finished x q u 4 := by
  have hd : Valid 4 := by decide
  generalize e : rank x q k = n
  induction n using Nat.strongRecOn generalizing k with
  | ind n ih =>
    refine Classical.byContradiction fun no => ?_
    have pending := persist (fun u => ev x q offered u 4 = true ∧ rank x q u = n)
      (a := k) ⟨valid,e⟩ (by
        intro u ku h
        have law := (q.law r u hd).localCase rfl
        cases take : ev x q taken u 4 with
        | false =>
          obtain ⟨v,eq⟩ := law.stall h.1 take
          exact ⟨v,(congrArg BitVec.toNat (eq rd)).trans h.2⟩
        | true =>
          cases last : ev x q lastS u 4 with
          | true => exact False.elim (no ⟨u,ku,take,last⟩)
          | false =>
            obtain ⟨v,lt⟩ := law.decrease rd take last
            have lt' : rank x q (u+1) < n := by rw [← h.2]; exact lt
            obtain ⟨b,ub,fin⟩ := ih _ lt' v rfl
            exact False.elim (no ⟨b,by omega,fin⟩))
    obtain ⟨u,ku,rdy,solo⟩ := f.gap 4 hd k
    have take := (q.law r u hd).serve (pending u ku).1 rdy solo (.inl rd)
    cases last : ev x q lastS u 4 with
    | true => exact no ⟨u,ku,take,last⟩
    | false =>
      obtain ⟨v,lt⟩ := ((q.law r u hd).localCase rfl).decrease rd take last
      have lt' : rank x q (u+1) < n := by rw [← (pending u ku).2]; exact lt
      obtain ⟨b,ub,fin⟩ := ih _ lt' v rfl
      exact no ⟨b,by omega,fin⟩

theorem every_write_beat (r : Stream x) (wrq : q.write = true)
    (beat : ev x q wBeat k = true) :
    ∃ d, Valid d ∧ ev x q wSent k d = true ∧ ev x q wOK k d = true ∧
      ∃ a, a < k ∧ ev x q startW a d = true ∧
        ∀ u, a < u → u ≤ k → ev x q startW u d = false := by
  have ex : ∃ d, Valid d ∧ ev x q dataPhase k d = true := by
    unfold ev at beat ⊢
    rw [wrq] at beat
    simp only [wrq]
    rcases ((q.law r k (by decide : Valid 0)).write wrq).owner beat with h|h|h|h|h
    · exact ⟨0,by decide,h⟩
    · exact ⟨1,by decide,h⟩
    · exact ⟨2,by decide,h⟩
    · exact ⟨3,by decide,h⟩
    · exact ⟨4,by decide,h⟩
  obtain ⟨d,hd,live⟩ := ex
  exact ⟨d,hd,write_payload r hd wrq live beat⟩

theorem write_data (r : Stream x) (f : Fair x q) (w : q.write = true)
    (hd : Valid d) (sent : ev x q dispatch a d = true) :
    ∃ l, Burst x q d a l := by
  have starts : ev x q startW a d = true := by
    unfold ev at sent ⊢
    rw [w] at sent ⊢
    exact ((q.law r a hd).write w).starts sent
  have next : ∀ u, ev x q dataPhase (u+1) d = (ev x q startW u d ||
      (ev x q dataPhase u d && !ev x q finishW u d)) := by
    intro u; unfold ev; rw [w]; exact ((q.law r u hd).write w).next
  have active : ∀ v, a < v → (∀ u, a < u → u < v → ev x q finishW u d ≠ true) →
      ev x q dataPhase v d = true := by
    intro v
    induction v with
    | zero => omega
    | succ v ih =>
      intro lt none
      rw [next]
      by_cases e : v = a
      · subst v; rw [starts]; rfl
      have prev := ih (by omega) (fun u lo hi => none u lo (by omega))
      have h : ev x q finishW v d = false := by simpa using none v (by omega) (by omega)
      rw [prev,h]; simp
  have ex : ∃ l, a < l ∧ ev x q finishW l d = true := by
    refine Classical.byContradiction fun no => ?_
    have live := fun u (lt : a < u) => active u lt (fun j aj _ fin => no ⟨j,aj,fin⟩)
    obtain ⟨n,an,valid,last⟩ := f.finalData w d hd a sent
    have blocked : ∀ u, n ≤ u → ev x q wValid u d = true → ev x q wLast u d = true →
        ev x q wReady u d = false := by
      intro u nu v h
      cases readyW : ev x q wReady u d with
      | false => rfl
      | true =>
        have act := live u (by omega)
        apply False.elim
        refine no ⟨u,by omega,?_⟩
        unfold ev at act v h readyW ⊢
        rw [w] at act v h readyW ⊢
        unfold finishW
        rw [(((q.law r u hd).write w).forward act).2.1,v,h,readyW]
        rfl
    by_cases localD : d = 4
    · have ry := ((q.law r n hd).localCase localD).readyLocal w (live n an)
      exact Bool.noConfusion ((blocked n (by omega) valid last).symm.trans ry)
    obtain ⟨u,nu,readyW⟩ := f.sink w d hd localD n
    have hold := persist (fun u => ev x q wValid u d = true ∧ ev x q wLast u d = true)
      (a := n) ⟨valid,last⟩ (fun v nv h =>
        f.holdData w d hd v (live v (by omega)) h.1 h.2 (blocked v nv h.1 h.2))
    exact Bool.noConfusion ((blocked u nu (hold u nu).1 (hold u nu).2).symm.trans readyW)
  obtain ⟨l,⟨al,fin⟩,first⟩ := earliest _ ex
  exact ⟨l,sent,al,fin,fun u lo hi => active u lo (fun v av vu h => first v (by omega) ⟨av,h⟩)⟩

theorem write_reply (r : Stream x) (f : Fair x q) (echo : Echo x q) (w : q.write = true)
    (hd : Valid d) {l : Nat} (burst : Burst x q d a l) :
    ∃ u, l < u ∧ Finished x q u d := by
  refine Classical.byContradiction fun no => ?_
  have miss : ∀ u, l < u → ev x q taken u d = false := by
    intro u lu
    cases h : ev x q taken u d with
    | false => rfl
    | true => exact False.elim (no ⟨u,lu,h,by simp [ev,lastS,w]⟩)
  have resp : ∀ u, ev x q bPhase (u+1) d = ((ev x q dataPhase u d && ev x q finishW u d) ||
      (ev x q bPhase u d && !ev x q doneB u d)) := by
    intro u
    unfold ev
    rw [w]
    exact ((q.law r u hd).write w).resp
  obtain ⟨sent,al,fin,data⟩ := burst
  have init : ev x q bPhase (l+1) d = true := by
    rw [resp,data l al (by omega),fin]; rfl
  by_cases e : d = 4
  · have keep := persist (fun u => u ≤ l+1 → ev x q stored u d = true)
      (a := a+1) (fun _ => ((q.law r a hd).localCase e).store w sent)
      (fun u au ih hi => ((q.law r u hd).localCase e).keep w
        (data u au (by omega)) (ih (by omega)))
    have live := persist (fun u => ev x q bPhase u d = true ∧ ev x q stored u d = true)
      (a := l+1) ⟨init,keep _ (by omega) (by omega)⟩ (by
        intro u lu pair
        obtain ⟨_,acc,hold⟩ := ((q.law r u hd).localCase e).write w pair.1 pair.2
        cases h : ev x q doneB u d with
        | true => exact False.elim (Bool.noConfusion ((miss u lu).symm.trans (acc h)))
        | false => exact ⟨by simp [resp u,pair.1,h],hold h⟩)
    obtain ⟨k,lk,ry,solo⟩ := f.gap d hd (l+1)
    obtain ⟨phase,st⟩ := live k lk
    have offer := (((q.law r k hd).localCase e).write w phase st).1
    exact Bool.noConfusion ((miss k lk).symm.trans ((q.law r k hd).serve offer ry solo (.inr phase)))
  have b : Burst x q d a l := ⟨sent,al,fin,data⟩
  have silent : ∀ u, l < u → ev x q doneB u d = false := by
    intro u lu
    cases h : ev x q doneB u d with
    | false => rfl
    | true =>
      obtain ⟨k,⟨lk,done⟩,first⟩ := earliest (fun v => l < v ∧ ev x q doneB v d = true) ⟨u,lu,h⟩
      have offer := echo w d hd e a l b k lk (by
        intro v lv vk
        simpa using (show ev x q doneB v d ≠ true from fun hv => first v vk ⟨lv,hv⟩)) done
      exact False.elim (Bool.noConfusion ((miss k lk).symm.trans ((q.law r k hd).accept done offer)))
  have phase := persist (fun u => ev x q bPhase u d = true) (a := l+1) init
    (fun u lu ih => by simp [resp u,ih,silent u lu])
  obtain ⟨n,ln,v⟩ := f.reply w d hd e a l b
  have held := persist (fun u => ev x q offered u d = true) (a := n) v
    (fun u nu ih => f.holdReply w d hd e u ih (miss u (by omega)))
  obtain ⟨k,nk,ry,solo⟩ := f.gap d hd n
  have take := (q.law r k hd).serve (held k nk) ry solo (.inr (phase k (by omega)))
  exact Bool.noConfusion ((miss k (by omega)).symm.trans take)

theorem eventual_delivery (r : Stream x) (legal : LegalSources x q) (f : Fair x q)
    (echo : Echo x q) (start : ev x q issue a = true) :
    ∃ b, Pending x q a b ∧ ev x q retired b = true ∧
      ev x q taken b (target x q a) = true ∧ ev x q payloadOK b (target x q a) = true := by
  have hd : Valid (target x q a) := dest_valid _ _ _ _
  have sent := (route r start).1
  have ex : ∃ u, a < u ∧ Finished x q u (target x q a) := by
    cases w : q.write with
    | true =>
      obtain ⟨l,burst⟩ := write_data r f w hd sent
      obtain ⟨u,lu,fin⟩ := write_reply r f echo w hd burst
      exact ⟨u,Nat.lt_trans burst.2.1 lu,fin⟩
    | false =>
      by_cases e : target x q a = 4
      · have v : ev x q offered (a+1) (target x q a) = true :=
          ((q.law r a hd).localCase e).read w sent
        rw [e] at v ⊢
        exact default_read r f w v
      exact external_read r f w hd e sent
  obtain ⟨u,au,take,last⟩ := ex
  obtain ⟨recv,eqLast,_⟩ := (q.law r u hd).pass take
  obtain ⟨b,⟨ab,ret⟩,first⟩ := earliest (fun v => a < v ∧ ev x q retired v = true)
    ⟨u,au,retire_iff.mpr ⟨recv,eqLast.trans last⟩⟩
  have p : Pending x q a b := ⟨ab,start,fun v av vb h => first v vb ⟨av,h⟩⟩
  obtain ⟨j,d,pj,_,dst,_,takenB,ok,_⟩ := provenance r legal (retire_iff.mp ret).1
  have eq := pending_unique r pj p
  subst j
  rw [dst]
  exact ⟨b,p,ret,takenB,ok⟩

/-- The write that eventually completes cannot retire during its own data
phase. Every accepted beat in the interval belongs to this dispatch. -/
theorem write_transaction (r : Stream x) (legal : LegalSources x q) (f : Fair x q)
    (echo : Echo x q) (w : q.write = true) (start : ev x q issue a = true) :
    ∃ l b, Burst x q (target x q a) a l ∧ l < b ∧ Pending x q a b ∧
      ev x q retired b = true ∧ ev x q taken b (target x q a) = true ∧
      ev x q payloadOK b (target x q a) = true ∧
      ∀ k, a < k → k ≤ l → ev x q wBeat k = true →
        ev x q wSent k (target x q a) = true ∧ ev x q wOK k (target x q a) = true := by
  have hd : Valid (target x q a) := dest_valid _ _ _ _
  obtain ⟨l,burst⟩ := write_data r f w hd (route r start).1
  obtain ⟨b,p,ret,take,ok⟩ := eventual_delivery r legal f echo start
  refine ⟨l,b,burst,?_,p,ret,take,ok,?_⟩
  · apply Nat.lt_of_not_ge
    intro le
    have data := burst.2.2.2 b p.1 le
    unfold ev at take data
    rw [w] at take data
    have reply := ((q.law r b hd).write w).response take
    simp only [dataPhase,bPhase,YosysLean.equalBits,beq_iff_eq] at data reply
    rw [data] at reply
    contradiction
  · intro k ak kl beat
    obtain ⟨sent,payload,_⟩ := write_payload r hd w (burst.2.2.2 k ak kl) beat
    exact ⟨sent,payload⟩

#print axioms write_transaction
#print axioms conservation
#print axioms serialized
#print axioms provenance
#print axioms every_write_beat
#print axioms eventual_delivery
end
end Nic400.Fabric
