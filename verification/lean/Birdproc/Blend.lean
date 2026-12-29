namespace Birdproc.Blend

def axisWeight (len overlap i : Nat) : Nat :=
  1 + min (min i (len - 1 - i)) overlap

def axisWeights (len overlap : Nat) : List Nat :=
  (List.range len).map (axisWeight len overlap)

theorem axisWeight_pos (len overlap i : Nat) : 0 < axisWeight len overlap i := by
  unfold axisWeight
  omega

theorem axisWeights_pos {len overlap : Nat} :
    ∀ w ∈ axisWeights len overlap, 0 < w := by
  intro w hw
  unfold axisWeights at hw
  simp only [List.mem_map] at hw
  obtain ⟨i, _, rfl⟩ := hw
  exact axisWeight_pos len overlap i

def listSumNat : List Nat → Nat
  | [] => 0
  | w :: ws => w + listSumNat ws

def listSumRat : List Rat → Rat
  | [] => 0
  | r :: rs => r + listSumRat rs

def normalizedWeights (ws : List Nat) : List Rat :=
  let total : Rat := Rat.ofInt (listSumNat ws)
  ws.map (fun (w : Nat) => Rat.ofInt w / total)

private theorem rat_zero_div (c : Rat) : (0 : Rat) / c = 0 := by
  rw [Rat.div_def, Rat.zero_mul]

private theorem rat_add_div (a b c : Rat) : a / c + b / c = (a + b) / c := by
  rw [Rat.div_def, Rat.div_def, Rat.div_def, Rat.add_mul]

private theorem rat_ofInt_nat_add (a b : Nat) :
    Rat.ofInt (a + b : Nat) = Rat.ofInt a + Rat.ofInt b := by
  rw [Int.natCast_add]
  exact Rat.intCast_add a b

private theorem sum_div_const (ws : List Nat) (c : Rat) :
    listSumRat (ws.map (fun (w : Nat) => Rat.ofInt w / c)) = Rat.ofInt (listSumNat ws) / c := by
  induction ws with
  | nil =>
    simp only [List.map_nil, listSumRat, listSumNat]
    rw [show Rat.ofInt (0 : Nat) = (0 : Rat) from rfl, rat_zero_div]
  | cons w ws ih =>
    simp only [List.map_cons, listSumRat, listSumNat, ih, rat_ofInt_nat_add]
    exact rat_add_div (Rat.ofInt w) (Rat.ofInt (listSumNat ws)) c

private theorem listSumNat_pos_of_nonempty_pos {ws : List Nat}
    (hne : ws ≠ []) (hpos : ∀ w ∈ ws, 0 < w) : 0 < listSumNat ws := by
  cases ws with
  | nil => contradiction
  | cons w ws =>
    have hw : 0 < w := hpos w List.mem_cons_self
    unfold listSumNat
    omega

private theorem rat_ofInt_nat_ne_zero {n : Nat} (h : 0 < n) : Rat.ofInt n ≠ 0 := by
  intro heq
  have hnum := congrArg Rat.num heq
  simp [Rat.ofInt] at hnum
  omega

theorem normalizedWeight_sum_eq_one {ws : List Nat}
    (hne : ws ≠ []) (hpos : ∀ w ∈ ws, 0 < w) :
    listSumRat (normalizedWeights ws) = (1 : Rat) := by
  unfold normalizedWeights
  rw [sum_div_const]
  have hsum_pos : 0 < listSumNat ws := listSumNat_pos_of_nonempty_pos hne hpos
  have hne_zero : Rat.ofInt (listSumNat ws) ≠ 0 := rat_ofInt_nat_ne_zero hsum_pos
  rw [Rat.div_def, Rat.mul_inv_cancel _ hne_zero]

theorem nat_weight_bound : 9 * (512 + 1) * (512 + 1) < 2 ^ 32 := by
  decide

def maskAlpha (mask strength : Nat) : Nat :=
  (mask * strength + 127) / 255

theorem maskAlpha_le_strength {mask strength : Nat} (hmask : mask ≤ 255) :
    maskAlpha mask strength ≤ strength := by
  unfold maskAlpha
  have hmul : mask * strength ≤ 255 * strength := Nat.mul_le_mul_right strength hmask
  omega

end Birdproc.Blend
