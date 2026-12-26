"""Cohere verbatim prompts and fine-tuning conventions, keyed by app language."""
from typing import NamedTuple


class Language(NamedTuple):
    token: int
    fleurs: str
    metric: str = "WER"
    separator: str = " "


LANGUAGES = {
    "ar": Language(28, "ar_eg"),
    "de": Language(76, "de_de"),
    "el": Language(77, "el_gr"),
    "en": Language(62, "en_us"),
    "es": Language(169, "es_419"),
    "fr": Language(69, "fr_fr"),
    "it": Language(97, "it_it"),
    "ja": Language(98, "ja_jp", "CER", ""),
    "ko": Language(110, "ko_kr", "CER"),
    "nl": Language(60, "nl_nl"),
    "pl": Language(148, "pl_pl"),
    "pt": Language(149, "pt_br"),
    "vi": Language(194, "vi_vn"),
    "zh": Language(50, "cmn_hans_cn", "CER", ""),
}
