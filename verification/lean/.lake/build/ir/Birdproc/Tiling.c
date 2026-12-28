// Lean compiler output
// Module: Birdproc.Tiling
// Imports: public import Init public meta import Init
#include <lean/lean.h>
#if defined(__clang__)
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wunused-label"
#elif defined(__GNUC__) && !defined(__CLANG__)
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wunused-label"
#pragma GCC diagnostic ignored "-Wunused-but-set-variable"
#endif
#ifdef __cplusplus
extern "C" {
#endif
lean_object* lean_nat_add(lean_object*, lean_object*);
uint8_t lean_nat_dec_lt(lean_object*, lean_object*);
lean_object* lean_nat_sub(lean_object*, lean_object*);
lean_object* lean_array_to_list(lean_object*);
uint8_t lean_nat_dec_le(lean_object*, lean_object*);
lean_object* l_List_reverse___redArg(lean_object*);
lean_object* l_List_foldl___at___00Array_appendList_spec__0___redArg(lean_object*, lean_object*);
lean_object* lean_mk_empty_array_with_capacity(lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg___boxed(lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux(lean_object*, lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___boxed(lean_object*, lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpans(lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpans___boxed(lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0(lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0___boxed(lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1(lean_object*, lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1___boxed(lean_object*, lean_object*, lean_object*, lean_object*, lean_object*);
static const lean_array_object lp_birdproc_Birdproc_Tiling_tileSpans___closed__0_value = {.m_header = {.m_rc = 0, .m_cs_sz = sizeof(lean_array_object) + sizeof(void*)*0, .m_other = 0, .m_tag = 246}, .m_size = 0, .m_capacity = 0, .m_data = {}};
static const lean_object* lp_birdproc_Birdproc_Tiling_tileSpans___closed__0 = (const lean_object*)&lp_birdproc_Birdproc_Tiling_tileSpans___closed__0_value;
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_tileSpans(lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_tileSpans___boxed(lean_object*, lean_object*, lean_object*, lean_object*);
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(lean_object* v_extent_1_, lean_object* v_tile_2_, lean_object* v_step_3_, lean_object* v_start_4_){
_start:
{
lean_object* v___x_5_; uint8_t v___x_6_; 
v___x_5_ = lean_nat_add(v_start_4_, v_tile_2_);
v___x_6_ = lean_nat_dec_lt(v___x_5_, v_extent_1_);
lean_dec(v___x_5_);
if (v___x_6_ == 0)
{
lean_object* v___x_7_; lean_object* v___x_8_; lean_object* v___x_9_; lean_object* v___x_10_; 
lean_dec(v_start_4_);
v___x_7_ = lean_nat_sub(v_extent_1_, v_tile_2_);
v___x_8_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v___x_8_, 0, v___x_7_);
lean_ctor_set(v___x_8_, 1, v_tile_2_);
v___x_9_ = lean_box(0);
v___x_10_ = lean_alloc_ctor(1, 2, 0);
lean_ctor_set(v___x_10_, 0, v___x_8_);
lean_ctor_set(v___x_10_, 1, v___x_9_);
return v___x_10_;
}
else
{
lean_object* v___x_11_; lean_object* v___x_12_; lean_object* v___x_13_; lean_object* v___x_14_; 
lean_inc(v_tile_2_);
lean_inc(v_start_4_);
v___x_11_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v___x_11_, 0, v_start_4_);
lean_ctor_set(v___x_11_, 1, v_tile_2_);
v___x_12_ = lean_nat_add(v_start_4_, v_step_3_);
lean_dec(v_start_4_);
v___x_13_ = lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(v_extent_1_, v_tile_2_, v_step_3_, v___x_12_);
v___x_14_ = lean_alloc_ctor(1, 2, 0);
lean_ctor_set(v___x_14_, 0, v___x_11_);
lean_ctor_set(v___x_14_, 1, v___x_13_);
return v___x_14_;
}
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg___boxed(lean_object* v_extent_15_, lean_object* v_tile_16_, lean_object* v_step_17_, lean_object* v_start_18_){
_start:
{
lean_object* v_res_19_; 
v_res_19_ = lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(v_extent_15_, v_tile_16_, v_step_17_, v_start_18_);
lean_dec(v_step_17_);
lean_dec(v_extent_15_);
return v_res_19_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux(lean_object* v_extent_20_, lean_object* v_tile_21_, lean_object* v_step_22_, lean_object* v_start_23_, lean_object* v_hstep_24_){
_start:
{
lean_object* v___x_25_; 
v___x_25_ = lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(v_extent_20_, v_tile_21_, v_step_22_, v_start_23_);
return v___x_25_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpansAux___boxed(lean_object* v_extent_26_, lean_object* v_tile_27_, lean_object* v_step_28_, lean_object* v_start_29_, lean_object* v_hstep_30_){
_start:
{
lean_object* v_res_31_; 
v_res_31_ = lp_birdproc_Birdproc_Tiling_axisSpansAux(v_extent_26_, v_tile_27_, v_step_28_, v_start_29_, v_hstep_30_);
lean_dec(v_step_28_);
lean_dec(v_extent_26_);
return v_res_31_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpans(lean_object* v_extent_32_, lean_object* v_tile_33_, lean_object* v_overlap_34_){
_start:
{
uint8_t v___x_35_; 
v___x_35_ = lean_nat_dec_le(v_extent_32_, v_tile_33_);
if (v___x_35_ == 0)
{
uint8_t v___x_36_; 
v___x_36_ = lean_nat_dec_lt(v_overlap_34_, v_tile_33_);
if (v___x_36_ == 0)
{
lean_object* v___x_37_; 
lean_dec(v_tile_33_);
lean_dec(v_extent_32_);
v___x_37_ = lean_box(0);
return v___x_37_;
}
else
{
lean_object* v___x_38_; lean_object* v___x_39_; lean_object* v___x_40_; 
v___x_38_ = lean_nat_sub(v_tile_33_, v_overlap_34_);
v___x_39_ = lean_unsigned_to_nat(0u);
v___x_40_ = lp_birdproc_Birdproc_Tiling_axisSpansAux___redArg(v_extent_32_, v_tile_33_, v___x_38_, v___x_39_);
lean_dec(v___x_38_);
lean_dec(v_extent_32_);
return v___x_40_;
}
}
else
{
lean_object* v___x_41_; lean_object* v___x_42_; lean_object* v___x_43_; lean_object* v___x_44_; 
lean_dec(v_tile_33_);
v___x_41_ = lean_unsigned_to_nat(0u);
v___x_42_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v___x_42_, 0, v___x_41_);
lean_ctor_set(v___x_42_, 1, v_extent_32_);
v___x_43_ = lean_box(0);
v___x_44_ = lean_alloc_ctor(1, 2, 0);
lean_ctor_set(v___x_44_, 0, v___x_42_);
lean_ctor_set(v___x_44_, 1, v___x_43_);
return v___x_44_;
}
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_axisSpans___boxed(lean_object* v_extent_45_, lean_object* v_tile_46_, lean_object* v_overlap_47_){
_start:
{
lean_object* v_res_48_; 
v_res_48_ = lp_birdproc_Birdproc_Tiling_axisSpans(v_extent_45_, v_tile_46_, v_overlap_47_);
lean_dec(v_overlap_47_);
return v_res_48_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0(lean_object* v_ys_49_, lean_object* v_a_50_, lean_object* v_a_51_){
_start:
{
if (lean_obj_tag(v_a_50_) == 0)
{
lean_object* v___x_52_; 
v___x_52_ = l_List_reverse___redArg(v_a_51_);
return v___x_52_;
}
else
{
lean_object* v_head_53_; lean_object* v_tail_54_; lean_object* v___x_56_; uint8_t v_isShared_57_; uint8_t v_isSharedCheck_75_; 
v_head_53_ = lean_ctor_get(v_a_50_, 0);
v_tail_54_ = lean_ctor_get(v_a_50_, 1);
v_isSharedCheck_75_ = !lean_is_exclusive(v_a_50_);
if (v_isSharedCheck_75_ == 0)
{
v___x_56_ = v_a_50_;
v_isShared_57_ = v_isSharedCheck_75_;
goto v_resetjp_55_;
}
else
{
lean_inc(v_tail_54_);
lean_inc(v_head_53_);
lean_dec(v_a_50_);
v___x_56_ = lean_box(0);
v_isShared_57_ = v_isSharedCheck_75_;
goto v_resetjp_55_;
}
v_resetjp_55_:
{
lean_object* v_fst_58_; lean_object* v_snd_59_; lean_object* v___x_61_; uint8_t v_isShared_62_; uint8_t v_isSharedCheck_74_; 
v_fst_58_ = lean_ctor_get(v_head_53_, 0);
v_snd_59_ = lean_ctor_get(v_head_53_, 1);
v_isSharedCheck_74_ = !lean_is_exclusive(v_head_53_);
if (v_isSharedCheck_74_ == 0)
{
v___x_61_ = v_head_53_;
v_isShared_62_ = v_isSharedCheck_74_;
goto v_resetjp_60_;
}
else
{
lean_inc(v_snd_59_);
lean_inc(v_fst_58_);
lean_dec(v_head_53_);
v___x_61_ = lean_box(0);
v_isShared_62_ = v_isSharedCheck_74_;
goto v_resetjp_60_;
}
v_resetjp_60_:
{
lean_object* v_fst_63_; lean_object* v_snd_64_; lean_object* v___x_66_; 
v_fst_63_ = lean_ctor_get(v_ys_49_, 0);
v_snd_64_ = lean_ctor_get(v_ys_49_, 1);
lean_inc(v_snd_64_);
if (v_isShared_62_ == 0)
{
lean_ctor_set(v___x_61_, 1, v_snd_64_);
lean_ctor_set(v___x_61_, 0, v_snd_59_);
v___x_66_ = v___x_61_;
goto v_reusejp_65_;
}
else
{
lean_object* v_reuseFailAlloc_73_; 
v_reuseFailAlloc_73_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v_reuseFailAlloc_73_, 0, v_snd_59_);
lean_ctor_set(v_reuseFailAlloc_73_, 1, v_snd_64_);
v___x_66_ = v_reuseFailAlloc_73_;
goto v_reusejp_65_;
}
v_reusejp_65_:
{
lean_object* v___x_67_; lean_object* v___x_68_; lean_object* v___x_70_; 
lean_inc(v_fst_63_);
v___x_67_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v___x_67_, 0, v_fst_63_);
lean_ctor_set(v___x_67_, 1, v___x_66_);
v___x_68_ = lean_alloc_ctor(0, 2, 0);
lean_ctor_set(v___x_68_, 0, v_fst_58_);
lean_ctor_set(v___x_68_, 1, v___x_67_);
if (v_isShared_57_ == 0)
{
lean_ctor_set(v___x_56_, 1, v_a_51_);
lean_ctor_set(v___x_56_, 0, v___x_68_);
v___x_70_ = v___x_56_;
goto v_reusejp_69_;
}
else
{
lean_object* v_reuseFailAlloc_72_; 
v_reuseFailAlloc_72_ = lean_alloc_ctor(1, 2, 0);
lean_ctor_set(v_reuseFailAlloc_72_, 0, v___x_68_);
lean_ctor_set(v_reuseFailAlloc_72_, 1, v_a_51_);
v___x_70_ = v_reuseFailAlloc_72_;
goto v_reusejp_69_;
}
v_reusejp_69_:
{
v_a_50_ = v_tail_54_;
v_a_51_ = v___x_70_;
goto _start;
}
}
}
}
}
}
}
LEAN_EXPORT lean_object* lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0___boxed(lean_object* v_ys_76_, lean_object* v_a_77_, lean_object* v_a_78_){
_start:
{
lean_object* v_res_79_; 
v_res_79_ = lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0(v_ys_76_, v_a_77_, v_a_78_);
lean_dec_ref(v_ys_76_);
return v_res_79_;
}
}
LEAN_EXPORT lean_object* lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1(lean_object* v_width_80_, lean_object* v_tile_81_, lean_object* v_overlap_82_, lean_object* v_a_83_, lean_object* v_a_84_){
_start:
{
if (lean_obj_tag(v_a_83_) == 0)
{
lean_object* v___x_85_; 
lean_dec(v_tile_81_);
lean_dec(v_width_80_);
v___x_85_ = lean_array_to_list(v_a_84_);
return v___x_85_;
}
else
{
lean_object* v_head_86_; lean_object* v_tail_87_; lean_object* v___x_88_; lean_object* v___x_89_; lean_object* v___x_90_; lean_object* v___x_91_; 
v_head_86_ = lean_ctor_get(v_a_83_, 0);
v_tail_87_ = lean_ctor_get(v_a_83_, 1);
lean_inc(v_tile_81_);
lean_inc(v_width_80_);
v___x_88_ = lp_birdproc_Birdproc_Tiling_axisSpans(v_width_80_, v_tile_81_, v_overlap_82_);
v___x_89_ = lean_box(0);
v___x_90_ = lp_birdproc_List_mapTR_loop___at___00Birdproc_Tiling_tileSpans_spec__0(v_head_86_, v___x_88_, v___x_89_);
v___x_91_ = l_List_foldl___at___00Array_appendList_spec__0___redArg(v_a_84_, v___x_90_);
v_a_83_ = v_tail_87_;
v_a_84_ = v___x_91_;
goto _start;
}
}
}
LEAN_EXPORT lean_object* lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1___boxed(lean_object* v_width_93_, lean_object* v_tile_94_, lean_object* v_overlap_95_, lean_object* v_a_96_, lean_object* v_a_97_){
_start:
{
lean_object* v_res_98_; 
v_res_98_ = lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1(v_width_93_, v_tile_94_, v_overlap_95_, v_a_96_, v_a_97_);
lean_dec(v_a_96_);
lean_dec(v_overlap_95_);
return v_res_98_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_tileSpans(lean_object* v_width_101_, lean_object* v_height_102_, lean_object* v_tile_103_, lean_object* v_overlap_104_){
_start:
{
lean_object* v___x_105_; lean_object* v___x_106_; lean_object* v___x_107_; 
lean_inc(v_tile_103_);
v___x_105_ = lp_birdproc_Birdproc_Tiling_axisSpans(v_height_102_, v_tile_103_, v_overlap_104_);
v___x_106_ = ((lean_object*)(lp_birdproc_Birdproc_Tiling_tileSpans___closed__0));
v___x_107_ = lp_birdproc___private_Init_Data_List_Impl_0__List_flatMapTR_go___at___00Birdproc_Tiling_tileSpans_spec__1(v_width_101_, v_tile_103_, v_overlap_104_, v___x_105_, v___x_106_);
lean_dec(v___x_105_);
return v___x_107_;
}
}
LEAN_EXPORT lean_object* lp_birdproc_Birdproc_Tiling_tileSpans___boxed(lean_object* v_width_108_, lean_object* v_height_109_, lean_object* v_tile_110_, lean_object* v_overlap_111_){
_start:
{
lean_object* v_res_112_; 
v_res_112_ = lp_birdproc_Birdproc_Tiling_tileSpans(v_width_108_, v_height_109_, v_tile_110_, v_overlap_111_);
lean_dec(v_overlap_111_);
return v_res_112_;
}
}
lean_object* initialize_Init(uint8_t builtin);
lean_object* initialize_Init(uint8_t builtin);
void lean_initialize_runtime_module();
static bool _G_initialized = false;
LEAN_EXPORT lean_object* initialize_birdproc_Birdproc_Tiling(uint8_t builtin) {
lean_object * res;
if (_G_initialized) return lean_io_result_mk_ok(lean_box(0));
_G_initialized = true;
lean_initialize_runtime_module();
res = initialize_Init(builtin);
if (lean_io_result_is_error(res)) return res;
lean_dec_ref(res);
res = initialize_Init(builtin);
if (lean_io_result_is_error(res)) return res;
lean_dec_ref(res);
return lean_io_result_mk_ok(lean_box(0));
}
#ifdef __cplusplus
}
#endif
