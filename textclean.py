"""Post-processing for dictation: filler removal, stutter collapse, user replacement list (replacements.txt).

The model writes what was said, fillers included. The built-in rules are kept
deliberately narrow because many short sounds are also real words ("어" = informal yes, "음" = sound/tone,
"흠" = flaw, "어음" = promissory note, "엄" = surname). Only drawn-out fillers are removed by default:
"어어", "음음", "으음". Habits such as "이제", "뭐", or a plain "어"/"음" are removed only when listed in
replacements.txt as `이제 =>` (empty right side = drop it where it stands alone).
"""
import re
from pathlib import Path

FILLERS = re.compile(r"^(어{2,}|음{2,}|으+음+|어+음{2,})$")
# words people stutter on ("그 그", "이게 이게"); other repeats ("진짜 진짜", "하나 하나", "일 일 구") are kept
STUTTER = {"그", "이", "저", "그게", "이게", "저게", "그거", "이거", "저거", "그런", "이런", "저런", "그래서", "근데",
           "그러니까", "제가", "저는", "저희가", "뭐", "좀", "막", "이제", "어떤", "그냥", "약간"}
PUNCT = ",.?!…~"
SENT_END = ".?!…"


def _core(tok):
    return tok.strip(PUNCT)


def _bounded(phrase):
    """Regex for a phrase standing alone: not glued to other letters, punctuation after it allowed."""
    return r"(?<!\S)" + re.escape(phrase) + r"(?=[\s" + re.escape(PUNCT) + r"]|$)"


class Cleaner:
    def __init__(self, replacements_path=None):
        self.path = Path(replacements_path) if replacements_path else None
        self._mtime = None
        self.sub_re, self.sub_map, self.drop_words, self.drop_re = None, {}, set(), None
        self.reload()

    def reload(self):
        """(Re)read replacements.txt when it changed. Lines: `wrong => right`, `word =>` drops it, # comments.
        A missing file clears the rules. A file that cannot be read now (locked, bad encoding) keeps the old rules
        and is tried again next time."""
        if not self.path:
            return
        try:
            st = self.path.stat()
            m = (st.st_mtime_ns, st.st_size)  # size too: a save that keeps the timestamp still counts
        except FileNotFoundError:
            if self._mtime is not None:
                self._mtime = None
                self.sub_re, self.sub_map, self.drop_words, self.drop_re = None, {}, set(), None
            return
        except OSError:  # transient (network drive, permissions): keep the current rules
            return
        if m == self._mtime:
            return
        try:
            raw = self.path.read_bytes()
            try:
                text = raw.decode("utf-8-sig")
            except UnicodeDecodeError:
                text = raw.decode("cp949")  # saved as "ANSI" in an old Notepad
        except (OSError, UnicodeDecodeError):
            return
        subs, drops = {}, set()
        for line in text.splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=>" not in line:
                continue
            a, b = (re.sub(r"\s+", " ", s.strip()) for s in line.split("=>", 1))
            if not a:
                continue
            if b:
                subs[a] = b
            else:
                drops.add(a)
        keys = sorted(subs, key=len, reverse=True)  # longest first; one pass, so results are never re-replaced
        self.sub_re = re.compile("|".join(map(re.escape, keys))) if keys else None
        self.sub_map = subs
        self.drop_words = {d for d in drops if " " not in d}
        phrases = sorted((d for d in drops if " " in d), key=len, reverse=True)
        self.drop_re = re.compile("|".join(_bounded(p) for p in phrases)) if phrases else None
        self._mtime = m

    def __call__(self, text, fillers=True):
        self.reload()
        text = re.sub(r"\s+", " ", text)
        if fillers and self.drop_re:
            text = self.drop_re.sub(" ", text)
        out = []
        boundary = False  # a dropped filler carried punctuation: "그게 어어, 그게" keeps both 그게
        for t in text.split():
            c = _core(t)
            if fillers and c and (FILLERS.match(c) or c in self.drop_words):
                # keep sentence punctuation that was attached to the dropped word ("좋습니다 음." -> "좋습니다.")
                boundary = boundary or t != c
                tail = t[len(t.rstrip(PUNCT)):].strip(",")
                if tail and out and out[-1][-1:] not in SENT_END:
                    out[-1] = out[-1].rstrip(",") + tail
                continue
            if fillers and out and not boundary and c in STUTTER and out[-1] == c:
                # "그 그 사람" -> "그 사람"; not across punctuation ("그래. 그래?" stays)
                out[-1] = t
                continue
            boundary = False
            out.append(t)
        s = " ".join(out)
        if self.sub_re:
            s = self.sub_re.sub(lambda m: self.sub_map[m.group(0)], s)
        s = re.sub(r"\s+([,.?!])", r"\1", s)
        s = re.sub(r"^[,\s]+", "", s)
        s = re.sub(r",\s*([.?!])", r"\1", s)
        s = re.sub(r"\s{2,}", " ", s)
        return s.strip()
