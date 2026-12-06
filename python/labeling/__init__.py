"""Human-in-the-loop labeling tools for the eligibility parser (CP16 evaluation).

``export`` samples trials deterministically and pre-annotates every criterion
with the parser output, ``import_labels`` validates and merges the completed
CSV and measures inter-annotator agreement, and ``evaluate`` scores the parser
against the labels (segmentation, type F1, slot precision/recall, negation,
confidence calibration).
"""
