/**
 * Curated reference terms for the trial sheet.
 *
 * Definitions are short neutral paraphrases of public-domain consumer health
 * sources; the `source` link is the authority. Nothing here diagnoses or
 * advises a reader. A criterion's meaning is decided by the trial team.
 *
 * Every URL was checked for HTTP 200 on 2026-12-14.
 */

/** One reference entry behind a clickable criterion term. */
export interface ReferenceTerm {
  /** Stable id used by related-term links. */
  id: string
  /** Display label. */
  label: string
  /** Lowercase phrases the matcher looks for, longest first. */
  aliases: readonly string[]
  /** One or two neutral sentences. */
  definition: string
  /** Source name shown beside the link. */
  source: string
  /** Authoritative source URL. */
  url: string
  /** Related entries, by id. */
  related?: readonly string[]
  /** Query used for the "search trials" link; defaults to the label. */
  searchQuery?: string
}

/** Reference vocabulary shown in the trial sheet. */
export const REFERENCE_TERMS: readonly ReferenceTerm[] = [
  {
    id: 'cancer',
    label: 'Cancer',
    aliases: ['cancer', 'cancers', 'malignancy', 'malignant neoplasm'],
    definition:
      'A group of diseases in which abnormal cells divide without control and may invade nearby tissues.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/cancer',
    related: ['chemotherapy', 'immunotherapy', 'radiation-therapy'],
  },
  {
    id: 'chronic-kidney-disease',
    label: 'Chronic kidney disease',
    aliases: [
      'chronic kidney disease',
      'chronic kidney injury',
      'chronic renal disease',
      'chronic renal failure',
      'ckd',
    ],
    definition:
      'A long-term condition in which the kidneys are damaged and cannot filter blood as well as they should.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/chronic-kidney-disease',
    related: ['kidney-failure', 'dialysis', 'creatinine'],
  },
  {
    id: 'kidney-failure',
    label: 'Kidney failure',
    aliases: [
      'kidney failure',
      'renal failure',
      'end-stage kidney disease',
      'end stage kidney disease',
      'end-stage renal disease',
      'esrd',
    ],
    definition:
      'When the kidneys stop working well enough to filter waste and extra fluid from the blood.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/kidneyfailure.html',
    related: ['dialysis', 'organ-transplant', 'chronic-kidney-disease'],
  },
  {
    id: 'diabetes',
    label: 'Diabetes',
    aliases: [
      'diabetes',
      'diabetic',
      'type 1 diabetes',
      'type 2 diabetes',
      'type i diabetes',
      'type ii diabetes',
    ],
    definition:
      'A condition in which blood glucose (sugar) is too high because the body does not make or use insulin properly.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/diabetes.html',
    related: ['glucose-control-medications', 'hba1c'],
  },
  {
    id: 'glucose-control-medications',
    label: 'Medicines that affect glucose control',
    aliases: [
      'medications which interfere with glucose control',
      'medications that interfere with glucose control',
      'medications which interfere glucose control',
      'medications that affect glucose control',
      'diabetes medications',
      'glucose-lowering medications',
      'antidiabetic medications',
    ],
    definition:
      'Medicines that can raise or lower blood glucose. The study team decides which medicines count for this criterion.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/diabetesmedicines.html',
    related: ['diabetes', 'corticosteroids'],
    searchQuery: 'diabetes medications',
  },
  {
    id: 'pregnancy',
    label: 'Pregnancy',
    aliases: ['pregnancy', 'pregnant', 'gestation', 'gestational'],
    definition: 'The time when a fetus develops in the uterus.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/pregnancy.html',
    related: ['breastfeeding'],
  },
  {
    id: 'breastfeeding',
    label: 'Breastfeeding',
    aliases: ['breastfeeding', 'breast-feeding', 'lactation'],
    definition: 'Feeding a baby breast milk.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/breastfeeding.html',
  },
  {
    id: 'hiv',
    label: 'HIV',
    aliases: ['hiv', 'human immunodeficiency virus'],
    definition:
      'A virus that attacks the immune system. Without treatment it can lead to AIDS.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/hiv.html',
  },
  {
    id: 'hepatitis',
    label: 'Hepatitis',
    aliases: ['hepatitis', 'hepatitis b', 'hepatitis c'],
    definition: 'Inflammation of the liver, most often caused by a virus.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/hepatitis.html',
  },
  {
    id: 'tuberculosis',
    label: 'Tuberculosis',
    aliases: ['tuberculosis', 'tb'],
    definition: 'A bacterial infection that usually affects the lungs.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/tuberculosis.html',
  },
  {
    id: 'epilepsy',
    label: 'Epilepsy',
    aliases: ['epilepsy', 'seizure disorder', 'seizures'],
    definition: 'A brain disorder that causes recurring seizures.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/epilepsy.html',
  },
  {
    id: 'organ-transplant',
    label: 'Organ transplant',
    aliases: ['organ transplant', 'transplant', 'transplantation'],
    definition:
      'Surgery that replaces a failing organ with a healthy organ from a donor.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/organtransplantation.html',
    related: ['dialysis', 'kidney-failure'],
  },
  {
    id: 'dialysis',
    label: 'Dialysis',
    aliases: ['dialysis', 'hemodialysis', 'haemodialysis', 'peritoneal dialysis'],
    definition:
      'A treatment that filters waste and extra fluid from the blood when the kidneys cannot.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/dialysis.html',
    related: ['kidney-failure', 'chronic-kidney-disease'],
  },
  {
    id: 'chemotherapy',
    label: 'Chemotherapy',
    aliases: ['chemotherapy', 'chemo'],
    definition:
      'Drugs used to kill cancer cells or stop them from growing.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/chemotherapy',
    related: ['cancer', 'radiation-therapy'],
  },
  {
    id: 'immunotherapy',
    label: 'Immunotherapy',
    aliases: ['immunotherapy', 'immune therapy'],
    definition: 'Treatment that helps the immune system fight cancer.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/immunotherapy',
    related: ['cancer'],
  },
  {
    id: 'radiation-therapy',
    label: 'Radiation therapy',
    aliases: ['radiation therapy', 'radiotherapy'],
    definition:
      'High-energy radiation used to damage cancer cells and shrink tumors.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/radiation-therapy',
    related: ['cancer', 'chemotherapy'],
  },
  {
    id: 'creatinine',
    label: 'Creatinine',
    aliases: ['creatinine', 'serum creatinine'],
    definition:
      'A waste product from muscle activity. A blood test measures how well the kidneys filter it.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/creatinine-test/',
    related: ['chronic-kidney-disease', 'kidney-failure'],
  },
  {
    id: 'hba1c',
    label: 'HbA1c',
    aliases: ['hba1c', 'hemoglobin a1c', 'haemoglobin a1c', 'a1c'],
    definition:
      'A blood test that shows average blood glucose over the past 2 to 3 months.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/hemoglobin-a1c-hba1c-test/',
    related: ['diabetes'],
  },
  {
    id: 'high-blood-pressure',
    label: 'High blood pressure',
    aliases: ['high blood pressure', 'hypertension'],
    definition:
      'Blood pressure that stays higher than normal and can damage organs over time.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/highbloodpressure.html',
  },
  {
    id: 'blood-thinners',
    label: 'Blood thinners',
    aliases: ['blood thinners', 'blood thinner', 'anticoagulants', 'anticoagulant'],
    definition: "Medicines that reduce the blood's ability to clot.",
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/bloodthinners.html',
  },
  {
    id: 'corticosteroids',
    label: 'Corticosteroids',
    aliases: ['corticosteroids', 'corticosteroid', 'steroids', 'steroid'],
    definition:
      'Medicines that reduce inflammation and suppress the immune system.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/steroids.html',
    related: ['glucose-control-medications'],
  },
  {
    id: 'hemoglobin',
    label: 'Hemoglobin',
    aliases: ['hemoglobin level', 'haemoglobin level', 'hemoglobin', 'haemoglobin', 'hgb'],
    definition:
      'The protein in red blood cells that carries oxygen. A hemoglobin test measures how much is in the blood.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/hemoglobin-test/',
    related: ['platelets'],
  },
  {
    id: 'platelets',
    label: 'Platelets',
    aliases: ['platelet counts', 'platelet count', 'thrombocytes', 'thrombocyte', 'platelets', 'platelet'],
    definition:
      'Small blood cells that help form clots and stop bleeding. A platelet count measures how many are in the blood.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/platelet',
    related: ['hemoglobin'],
  },
  {
    id: 'liver-function-tests',
    label: 'Liver function tests',
    aliases: ['liver function tests', 'liver function test', 'liver function', 'lfts', 'lft'],
    definition:
      'A group of blood tests that measure enzymes and proteins related to how the liver is working.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/liver-function-tests/',
    related: [
      'bilirubin',
      'alanine-aminotransferase',
      'aspartate-aminotransferase',
      'liver-disease',
      'hepatitis',
    ],
  },
  {
    id: 'bilirubin',
    label: 'Bilirubin',
    aliases: ['total bilirubin', 'serum bilirubin', 'bilirubin'],
    definition:
      'A yellow substance made when red blood cells break down. A bilirubin test measures its level in the blood.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/bilirubin-blood-test/',
    related: ['liver-function-tests', 'liver-disease', 'hepatitis'],
  },
  {
    id: 'alanine-aminotransferase',
    label: 'Alanine aminotransferase (ALT)',
    aliases: ['alanine aminotransferase'],
    definition:
      'An enzyme found mainly in the liver. A blood test measures it to check for liver injury.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/alt-blood-test/',
    related: [
      'liver-function-tests',
      'aspartate-aminotransferase',
      'bilirubin',
      'liver-disease',
    ],
    searchQuery: 'ALT blood test',
  },
  {
    id: 'aspartate-aminotransferase',
    label: 'Aspartate aminotransferase (AST)',
    aliases: ['aspartate aminotransferase'],
    definition:
      'An enzyme found in the liver, heart and muscles. A blood test measures it to check for tissue damage.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/ast-test/',
    related: [
      'liver-function-tests',
      'alanine-aminotransferase',
      'bilirubin',
      'liver-disease',
    ],
    searchQuery: 'AST blood test',
  },
  {
    id: 'egfr',
    label: 'eGFR',
    aliases: [
      'estimated glomerular filtration rate',
      'glomerular filtration rate',
      'egfr',
      'gfr',
    ],
    definition:
      'An estimate of how much blood the kidneys filter each minute, calculated from a creatinine blood test and other factors.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/glomerular-filtration-rate-gfr-test/',
    related: [
      'creatinine',
      'creatinine-clearance',
      'chronic-kidney-disease',
      'kidney-failure',
    ],
    searchQuery: 'eGFR kidney function',
  },
  {
    id: 'creatinine-clearance',
    label: 'Creatinine clearance',
    aliases: ['creatinine clearance', 'creatinine clearances'],
    definition:
      'A measure of how well the kidneys filter waste, estimated from creatinine levels and other factors.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/creatinine-clearance',
    related: [
      'creatinine',
      'egfr',
      'chronic-kidney-disease',
      'kidney-failure',
    ],
  },
  {
    id: 'asthma',
    label: 'Asthma',
    aliases: ['asthma', 'asthmatic'],
    definition:
      'A chronic condition in which the airways narrow and swell, causing wheezing, coughing and shortness of breath.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/asthma.html',
    related: ['copd'],
  },
  {
    id: 'copd',
    label: 'COPD',
    aliases: [
      'chronic obstructive pulmonary disease',
      'chronic obstructive lung disease',
      'copd',
    ],
    definition:
      'A group of lung diseases that make it hard to breathe, including chronic bronchitis and emphysema.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/copd.html',
    related: ['asthma'],
  },
  {
    id: 'heart-failure',
    label: 'Heart failure',
    aliases: ['congestive heart failure', 'heart failure', 'cardiac failure'],
    definition:
      "A condition in which the heart cannot pump enough blood for the body's needs.",
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/heartfailure.html',
    related: ['high-blood-pressure', 'stroke', 'ecg'],
  },
  {
    id: 'stroke',
    label: 'Stroke',
    aliases: [
      'cerebrovascular accidents',
      'cerebrovascular accident',
      'strokes',
      'stroke',
    ],
    definition: 'Damage to the brain from a blocked or burst blood vessel.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/stroke.html',
    related: ['high-blood-pressure', 'heart-failure', 'antiplatelets'],
  },
  {
    id: 'liver-disease',
    label: 'Liver disease',
    aliases: [
      'liver diseases',
      'liver disease',
      'hepatic diseases',
      'hepatic disease',
    ],
    definition:
      'A range of conditions that damage the liver, such as hepatitis, cirrhosis and fatty liver disease.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/liverdiseases.html',
    related: ['hepatitis', 'liver-function-tests', 'bilirubin'],
  },
  {
    id: 'autoimmune-disease',
    label: 'Autoimmune disease',
    aliases: [
      'autoimmune diseases',
      'autoimmune disease',
      'autoimmune disorders',
      'autoimmune disorder',
      'autoimmune',
    ],
    definition:
      "A condition in which the immune system attacks the body's own tissues by mistake.",
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/autoimmunediseases.html',
    related: ['lupus', 'rheumatoid-arthritis', 'multiple-sclerosis'],
  },
  {
    id: 'lupus',
    label: 'Lupus',
    aliases: ['systemic lupus erythematosus', 'lupus'],
    definition:
      'A chronic autoimmune disease that can affect joints, skin, kidneys, blood and other organs.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lupus.html',
    related: ['autoimmune-disease', 'rheumatoid-arthritis'],
  },
  {
    id: 'rheumatoid-arthritis',
    label: 'Rheumatoid arthritis',
    aliases: ['rheumatoid arthritis'],
    definition:
      'A chronic autoimmune disease that causes joint pain, swelling and stiffness.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/rheumatoidarthritis.html',
    related: ['autoimmune-disease', 'lupus'],
  },
  {
    id: 'multiple-sclerosis',
    label: 'Multiple sclerosis',
    aliases: ['multiple sclerosis'],
    definition:
      'A disease in which the immune system damages the protective covering of nerve fibers in the brain and spinal cord.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/multiplesclerosis.html',
    related: ['autoimmune-disease'],
  },
  {
    id: 'parkinsons-disease',
    label: "Parkinson's disease",
    aliases: [
      "parkinson's disease",
      'parkinson’s disease',
      'parkinson disease',
      'parkinsons disease',
      "parkinson's",
      'parkinson’s',
      'parkinsons',
    ],
    definition:
      'A progressive brain disorder that affects movement, causing tremor and stiffness.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/parkinsonsdisease.html',
    related: ['alzheimers-disease'],
  },
  {
    id: 'alzheimers-disease',
    label: "Alzheimer's disease",
    aliases: [
      "alzheimer's disease",
      'alzheimer’s disease',
      'alzheimer disease',
      'alzheimers disease',
      "alzheimer's",
      'alzheimer’s',
      'alzheimers',
    ],
    definition:
      'A progressive brain disease that causes memory loss and changes in thinking and behavior.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/alzheimersdisease.html',
    related: ['parkinsons-disease'],
  },
  {
    id: 'depression',
    label: 'Depression',
    aliases: [
      'major depressive disorder',
      'depressive disorder',
      'depression',
    ],
    definition:
      'A common mood disorder that causes lasting sadness, loss of interest and other symptoms.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/depression.html',
    related: ['anxiety', 'bipolar-disorder'],
  },
  {
    id: 'anxiety',
    label: 'Anxiety',
    aliases: [
      'generalized anxiety disorder',
      'anxiety disorders',
      'anxiety disorder',
      'anxiety',
    ],
    definition:
      'A feeling of worry or fear that can become a disorder when it is intense or persistent.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/anxiety.html',
    related: ['depression'],
  },
  {
    id: 'bipolar-disorder',
    label: 'Bipolar disorder',
    aliases: ['bipolar disorder', 'bipolar disease', 'bipolar'],
    definition:
      'A mood disorder with periods of unusually high energy and periods of depression.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/bipolardisorder.html',
    related: ['depression'],
  },
  {
    id: 'schizophrenia',
    label: 'Schizophrenia',
    aliases: ['schizophrenia', 'schizophrenic'],
    definition:
      'A chronic brain disorder that can affect thinking, perception and behavior.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/schizophrenia.html',
  },
  {
    id: 'obesity',
    label: 'Obesity',
    aliases: ['obesity', 'obese'],
    definition:
      'A condition of excess body fat that raises the risk of other health problems.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/obesity.html',
    related: ['diabetes', 'high-blood-pressure'],
  },
  {
    id: 'metformin',
    label: 'Metformin',
    aliases: ['metformin'],
    definition: 'A medicine used to lower blood glucose in type 2 diabetes.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/druginfo/meds/a696005.html',
    related: ['diabetes', 'insulin'],
  },
  {
    id: 'insulin',
    label: 'Insulin',
    aliases: ['insulin', 'insulins'],
    definition:
      'A hormone that moves glucose from the blood into cells. As a medicine, it is injected to lower blood glucose.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/druginfo/meds/a682611.html',
    related: ['diabetes', 'metformin'],
  },
  {
    id: 'antiplatelets',
    label: 'Antiplatelet medicines',
    aliases: [
      'antiplatelet therapy',
      'antiplatelet medicines',
      'antiplatelet medicine',
      'anti-platelets',
      'anti-platelet',
      'antiplatelets',
      'antiplatelet',
    ],
    definition:
      'Medicines that make platelets less likely to clump and form clots.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/bloodthinners.html',
    related: ['blood-thinners', 'stroke', 'heart-failure'],
    searchQuery: 'antiplatelet medicines',
  },
  {
    id: 'nsaids',
    label: 'NSAIDs',
    aliases: [
      'nonsteroidal anti-inflammatory drugs',
      'non-steroidal anti-inflammatory drugs',
      'nonsteroidal anti-inflammatory drug',
      'non-steroidal anti-inflammatory drug',
      'nsaids',
      'nsaid',
    ],
    definition:
      'Medicines that reduce pain, fever and inflammation; common examples include ibuprofen and naproxen.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/painrelievers.html',
    related: ['corticosteroids'],
    searchQuery: 'NSAIDs',
  },
  {
    id: 'opioids',
    label: 'Opioids',
    aliases: ['opioids', 'opioid', 'opiates', 'opiate'],
    definition:
      'Strong pain medicines that act on the nervous system and can be addictive.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/opioid',
    searchQuery: 'opioids',
  },
  {
    id: 'antibiotics',
    label: 'Antibiotics',
    aliases: ['antibiotics', 'antibiotic'],
    definition:
      'Medicines that treat bacterial infections by killing bacteria or stopping their growth.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/antibiotics.html',
    searchQuery: 'antibiotics',
  },
  {
    id: 'antivirals',
    label: 'Antivirals',
    aliases: [
      'antiviral medicines',
      'antiviral drugs',
      'antivirals',
      'antiviral',
    ],
    definition:
      'Medicines that treat viral infections by stopping viruses from multiplying.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/antiviral',
    related: ['hiv'],
    searchQuery: 'antiviral medicines',
  },
  {
    id: 'vaccines',
    label: 'Vaccines',
    aliases: [
      'vaccinations',
      'vaccination',
      'immunizations',
      'immunization',
      'vaccines',
      'vaccine',
    ],
    definition:
      'Products that teach the immune system to recognize and fight a disease, usually given by injection.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/vaccines.html',
    searchQuery: 'vaccines',
  },
  {
    id: 'biopsy',
    label: 'Biopsy',
    aliases: ['biopsies', 'biopsy'],
    definition:
      'Removing a small sample of tissue to examine it under a microscope.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/biopsy.html',
    related: ['cancer'],
  },
  {
    id: 'surgery',
    label: 'Surgery',
    aliases: [
      'surgical procedures',
      'surgical procedure',
      'surgeries',
      'surgery',
    ],
    definition:
      'A medical procedure that treats a condition by operating on the body.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/surgery.html',
    related: ['organ-transplant'],
  },
  {
    id: 'mri',
    label: 'MRI',
    aliases: [
      'magnetic resonance imaging',
      'mri scans',
      'mri scan',
      'mri',
    ],
    definition:
      'An imaging test that uses magnets and radio waves to make detailed pictures of organs and tissues.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/mriscans.html',
    related: ['ct-scan'],
    searchQuery: 'MRI',
  },
  {
    id: 'ct-scan',
    label: 'CT scan',
    aliases: [
      'computed tomography',
      'cat scans',
      'cat scan',
      'ct scans',
      'ct scan',
    ],
    definition:
      'An imaging test that uses X-rays from several angles to make cross-sectional pictures of the body.',
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/ctscans.html',
    related: ['mri'],
    searchQuery: 'CT scan',
  },
  {
    id: 'ecg',
    label: 'ECG',
    aliases: [
      'electrocardiography',
      'electrocardiograms',
      'electrocardiogram',
      'ekg',
      'ecg',
    ],
    definition: "A test that records the heart's electrical activity.",
    source: 'MedlinePlus (NLM)',
    url: 'https://medlineplus.gov/lab-tests/electrocardiogram/',
    related: ['heart-failure'],
  },
  {
    id: 'placebo',
    label: 'Placebo',
    aliases: ['placebos', 'placebo'],
    definition:
      'A treatment with no active medicine, used for comparison in a clinical trial.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/placebo',
    related: ['randomized', 'double-blind'],
  },
  {
    id: 'randomized',
    label: 'Randomized trial',
    aliases: [
      'randomized controlled trial',
      'randomised controlled trial',
      'randomization',
      'randomisation',
      'randomized',
      'randomised',
      'randomly assigned',
    ],
    definition:
      'A trial in which participants are assigned by chance to different treatment groups.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/randomized-clinical-trial',
    related: ['placebo', 'double-blind', 'open-label'],
    searchQuery: 'randomized clinical trial',
  },
  {
    id: 'double-blind',
    label: 'Double-blind',
    aliases: [
      'double-blind',
      'double blind',
      'double-blinded',
      'double masked',
      'double-masked',
    ],
    definition:
      'A trial design in which neither participants nor researchers know who receives which treatment.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/double-blind-study',
    related: ['randomized', 'placebo', 'open-label'],
  },
  {
    id: 'open-label',
    label: 'Open-label',
    aliases: ['open-label', 'open label'],
    definition:
      'A trial in which participants and researchers know which treatment is being given.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/open-label-clinical-trial',
    related: ['randomized', 'double-blind'],
  },
  {
    id: 'informed-consent',
    label: 'Informed consent',
    aliases: ['informed consent'],
    definition:
      "The process of learning about a trial's purpose, risks and benefits before deciding whether to take part.",
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/informed-consent',
  },
  {
    id: 'adverse-event',
    label: 'Adverse event',
    aliases: [
      'adverse events',
      'adverse event',
      'adverse reactions',
      'adverse reaction',
      'side effects',
      'side effect',
    ],
    definition:
      'An unwanted or harmful effect that happens during a trial, whether or not it is caused by the treatment.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/adverse-event',
  },
  {
    id: 'performance-status',
    label: 'Performance status (ECOG)',
    aliases: [
      'eastern cooperative oncology group performance status',
      'ecog performance status',
      'performance status',
      'ecog',
    ],
    definition:
      'A score describing how well a person can carry out daily activities, used to judge whether a trial is suitable.',
    source: 'NCI Dictionary of Cancer Terms',
    url: 'https://www.cancer.gov/publications/dictionaries/cancer-terms/def/performance-status',
    searchQuery: 'ECOG performance status',
  },
]

/** Index by id, for related-term buttons. */
const REFERENCE_BY_ID = new Map(REFERENCE_TERMS.map((term) => [term.id, term]))

/** One reference entry by id, or `undefined` when the id is unknown. */
export function referenceById(id: string): ReferenceTerm | undefined {
  return REFERENCE_BY_ID.get(id)
}
