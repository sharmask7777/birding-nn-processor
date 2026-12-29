namespace Birdproc.Recipe

inductive Mode where
  | faithful
  | rescue
  deriving DecidableEq, Repr

inductive Model where
  | realplksrX2
  | bsrganX2
  | realplksrX4
  | bsrganX4
  deriving DecidableEq, Repr

def Model.isGenerative : Model → Bool
  | .realplksrX2 => false
  | .realplksrX4 => false
  | .bsrganX2 => true
  | .bsrganX4 => true

def Model.scale : Model → Nat
  | .realplksrX2 => 2
  | .bsrganX2 => 2
  | .realplksrX4 => 4
  | .bsrganX4 => 4

structure Policy where
  allowGenerative : Bool
  allow4x : Bool
  deriving DecidableEq, Repr

structure Dims where
  w : Nat
  h : Nat
  deriving DecidableEq, Repr

structure CropRect where
  x : Nat
  y : Nat
  w : Nat
  h : Nat
  deriving DecidableEq, Repr

def modeMatchesModel (mode : Mode) (model : Model) : Bool :=
  match mode, model.isGenerative with
  | .faithful, false => true
  | .rescue, true => true
  | _, _ => false

def validatePolicy (mode : Mode) (model : Model) (policy : Policy) : Bool :=
  modeMatchesModel mode model &&
  (!model.isGenerative || policy.allowGenerative) &&
  (!(model.scale == 4) || policy.allow4x)

def validateCrop (c : CropRect) (img : Dims) : Bool :=
  decide (0 < c.w ∧ 0 < c.h ∧ c.x + c.w ≤ img.w ∧ c.y + c.h ≤ img.h)

def outputDims (c : CropRect) (scale : Nat) : Dims :=
  { w := c.w * scale, h := c.h * scale }

theorem mode_model_bijection {mode : Mode} {model : Model} {policy : Policy}
    (h : validatePolicy mode model policy = true) :
    (mode = .faithful ↔ model.isGenerative = false) ∧
    (mode = .rescue ↔ model.isGenerative = true) := by
  cases mode <;> cases model <;> simp [validatePolicy, modeMatchesModel, Model.isGenerative] at h ⊢

theorem rescue_requires_opt_in {mode : Mode} {model : Model} {policy : Policy}
    (h : validatePolicy mode model policy = true) (hr : mode = .rescue) :
    policy.allowGenerative = true := by
  subst hr
  cases model <;> cases policy <;> simp [validatePolicy, modeMatchesModel, Model.isGenerative] at h ⊢
  all_goals exact h.1

theorem fourX_requires_opt_in {mode : Mode} {model : Model} {policy : Policy}
    (h : validatePolicy mode model policy = true) (hs : model.scale = 4) :
    policy.allow4x = true := by
  cases mode <;> cases model <;> cases policy <;>
    simp [validatePolicy, modeMatchesModel, Model.isGenerative, Model.scale] at h hs ⊢
  · exact h
  · exact h.2

theorem validatedCrop_within {c : CropRect} {img : Dims}
    (h : validateCrop c img = true) :
    0 < c.w ∧ 0 < c.h ∧ c.x + c.w ≤ img.w ∧ c.y + c.h ≤ img.h := by
  simpa [validateCrop] using h

theorem outputDims_eq {c : CropRect} {scale maxOutput : Nat}
    (hbud : (outputDims c scale).w * (outputDims c scale).h ≤ maxOutput) :
    let out := outputDims c scale
    out.w = c.w * scale ∧ out.h = c.h * scale ∧ out.w * out.h ≤ maxOutput := by
  exact ⟨rfl, rfl, hbud⟩

end Birdproc.Recipe
