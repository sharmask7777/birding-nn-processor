namespace Birdproc.Prepare

inductive PrepareOutput where
  | linearDng
  deriving DecidableEq, Repr

structure ValidatedPrepare where
  overlap : Nat
  keepOrientation : Bool
  output : PrepareOutput
  hOverlapMin : 16 ≤ overlap
  hOverlapMax : overlap ≤ 512
  hOverlapMult16 : overlap % 16 = 0
  hKeepOrientation : keepOrientation = true
  hOutput : output = PrepareOutput.linearDng

theorem prepareOutput_isLinearDng (cfg : ValidatedPrepare) :
    cfg.output = PrepareOutput.linearDng ∧
    cfg.keepOrientation = true ∧
    16 ≤ cfg.overlap ∧
    cfg.overlap ≤ 512 ∧
    cfg.overlap % 2 = 0 := by
  refine ⟨cfg.hOutput, cfg.hKeepOrientation, cfg.hOverlapMin, cfg.hOverlapMax, ?_⟩
  have h := cfg.hOverlapMult16
  omega

end Birdproc.Prepare
