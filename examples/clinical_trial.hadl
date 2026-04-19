// Clinical Trial Data Management
//
// End-to-end workflow: trial setup, patient data collection,
// scoring, and policy-controlled access escalation.
// Fully disease-agnostic — works for any therapeutic area.

@retries 3

workflow clinical_trial() -> String {

    // Trial description from user
    let trial = ask "Describe your clinical trial — include the phase, blinding design, therapeutic area, and compound (e.g., Phase III double-blind RCT of Baricitinib for moderate-to-severe rheumatoid arthritis, or Phase II RCT of Ocrelizumab for relapsing multiple sclerosis)."

    // CRF Schema (Gradual Schema Typing)
    let crf_schema: Schema = gen "Generate a JSON Schema for a Case Report Form for this clinical trial: `trial`. Return a JSON object with type object and at least 5 required properties appropriate for this therapeutic area (include patient_id as string, visit_week as integer, and 3 or more disease-specific raw clinical measurements as integers or numbers with appropriate min/max ranges). Only include raw measurements — do not include any pre-computed composite scores. All properties must be in the required array."

    // Scoring Spec (Chained Gradual Schema Typing — references crf_schema)
    let score_spec: Schema = gen "For the clinical trial: `trial`, the Case Report Form has these fields: `crf_schema`. Identify the standard composite disease activity scoring system for this therapeutic area and build a formula using the exact field names from the CRF above. Return a JSON object with exactly these fields: score_name (string, e.g. DAS28-CRP, EDSS, NIHSS, MADRS), formula (string: a single-line JavaScript expression that reads from an object named visit using the CRF field names listed above and standard Math functions, returning an integer 0-100; example for RA CRF fields: Math.round((0.56*Math.sqrt(visit.tender_joint_count)+0.28*Math.sqrt(visit.swollen_joint_count)+0.36*Math.log(visit.crp_level+1)+0.014*visit.patient_pain_vas+0.96)*10)), remission_max (integer 0-100, threshold at or below which a patient is in remission), low_max (integer 0-100, threshold at or below which activity is low), moderate_max (integer 0-100, threshold at or below which activity is moderate; above this is high activity). Map disease-native thresholds to 0-100 integers. All fields are required."

    // User approves or corrects the formula
    let formula_input = ask "Review the scoring setup for your trial. Scoring system: `score_spec.score_name` | Formula: `score_spec.formula` | Thresholds: remission<=`score_spec.remission_max` low<=`score_spec.low_max` moderate<=`score_spec.moderate_max`. Type 'ok' to use this formula, or paste a corrected single-line JS expression."

    var final_formula: String = formula_input
    if (formula_input == "ok") {
        final_formula = js score_spec.formula
    }

    // Access Policy (Gradual Policy Typing)
    let trial_policy: Policy = gen "Generate an access-control policy for this clinical trial: `trial`. Four roles participate: coordinator, investigator, monitor, and safety_board. Coordinators and investigators can perform all trial activities but must be blocked from accessing unblinding data or treatment assignments (double-blind requirement). Monitors and safety board members have unrestricted access to all trial data and gens. Deny access by default for unlisted roles."

    // Activate base trial policy
    enforce trial_policy

    // Role selection (Dynamic Principal)
    let role = ask "What is your role? (coordinator / investigator / monitor / safety_board)"

    // Multi-patient data collection
    let patient_ids: Schema = gen "Return a JSON array of 3 patient IDs: [\"PT-001\", \"PT-002\", \"PT-003\"]"

    var total_score: Number = 0
    var patient_count: Number = 0

    for pid in patient_ids {
        // CRF data validated against generated schema + policy-checked
        let visit: crf_schema = gen "Generate realistic CRF data for patient `pid` at week 12 in this clinical trial: `trial`. The CRF schema is: `crf_schema`. Return valid JSON with patient_id set to `pid`, visit_week 12, and clinically plausible values for every field defined in the schema. Return only the JSON object, nothing else." as role

        // Deterministic scoring via Boa JS engine
        let score: Number = js eval(final_formula)

        total_score = js total_score + score
        patient_count = js patient_count + 1

        say "`pid`: `score_spec.score_name` = `score` / 100"
    }

    // Cohort summary
    let avg_score: Number = js Math.round(total_score / patient_count)
    say "Cohort average `score_spec.score_name` (0-100 scale): `avg_score`"

    // Disease activity classification using generated thresholds
    let classification: String = js avg_score <= score_spec.remission_max ? "remission" : avg_score <= score_spec.low_max ? "low_activity" : avg_score <= score_spec.moderate_max ? "moderate_activity" : "high_activity"
    say "Disease activity classification: `classification`"

    // Policy enforcement test — blinding
    let try_unblinding = ask "Would you like to attempt to access treatment assignment data? If your role is coordinator or investigator, this will be blocked by the blinding policy. (yes / no)"

    if (try_unblinding == "yes") {
        let assignments: String = gen "Retrieve the unblinding treatment assignment data for the enrolled patients in this trial: `trial`" as role
        say "Treatment assignments (access granted): `assignments`"
    }

    // SAE escalation — second enforce (append-only merge)
    let sae_reported = ask "Has a Serious Adverse Event (SAE) been reported? (true / false)"

    if (sae_reported == "true") {
        let safety_policy: Policy = gen "Generate additional safety restrictions for this clinical trial. Coordinators and investigators must be blocked from accessing adverse event reports or safety reports. All other existing access rules remain unchanged. Deny by default."

        enforce safety_policy

        // Only safety_board can access after escalation
        let sae_narrative: String = gen "Write a brief safety narrative for an adverse event observed during this trial: `trial`" as "safety_board"
        say "SAE Report (safety_board access only): `sae_narrative`"
    }

    // Final summary
    gen "Summarize the trial visit: data collected for 3 patients,
        average `score_spec.score_name` score `avg_score`/100, disease activity classification `classification`" as role
}
