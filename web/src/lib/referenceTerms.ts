/**
 * Curated reference terms for the trial sheet.
 *
 * Definitions are short neutral paraphrases of public-domain consumer health
 * sources; the `source` link is the authority. Nothing here diagnoses or
 * advises a reader. A criterion's meaning is decided by the trial team.
 *
 * Every URL was checked for HTTP 200 on 2026-12-12.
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
    aliases: ['breastfeeding', 'breast-feeding', 'nursing', 'lactation'],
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
]

/** Index by id, for related-term buttons. */
const REFERENCE_BY_ID = new Map(REFERENCE_TERMS.map((term) => [term.id, term]))

/** One reference entry by id, or `undefined` when the id is unknown. */
export function referenceById(id: string): ReferenceTerm | undefined {
  return REFERENCE_BY_ID.get(id)
}
