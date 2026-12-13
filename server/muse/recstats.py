"""How the recommendations are doing, out of what was shown and what was played.

Two halves, both written since 2026-12-12: listens carry where they came from
(listens.source — a station, a made list, the booth), and every surface that offers songs
writes down what it offered (rec_impressions). Put together they answer the question the
weights in recommend.py were only ever guessed for: of what each surface puts in front of
somebody, how much do they play, and how much of that do they play through.

    python -m muse.cli recstats [days]
"""
from __future__ import annotations

from . import db

# A listen this long, or one the client called finished, was heard through; one shorter
# than recommend.SKIP_MS that was not finished was skipped (the booth's excepted there).
HEARD_MS = 90_000
SKIP_MS = 30_000

# How long after being shown a play still counts for the surface that showed it.
WINDOW_DAYS = 7


def by_source(days: int = 30) -> list[dict]:
    """Listens of the last [days] by where they came from: how many, how many heard
    through, how many skipped. `null` is the clients that do not say."""
    return [dict(r) for r in db.all_(
        """select coalesce(source, '(unsaid)') as source, count(*) as listens,
                  count(*) filter (where completed or ms_played >= %s) as heard,
                  -- the booth's short plays are where a DJ cut, not skips (recommend.taste)
                  count(*) filter (where not completed and ms_played < %s
                                     and coalesce(source, '') not in ('booth', 'autodj'))
                    as skipped,
                  count(distinct user_id) as people
             from listens where started_at > now() - %s * interval '1 day'
            group by 1 order by 2 desc""", (HEARD_MS, SKIP_MS, days))]


def by_surface(days: int = 30) -> list[dict]:
    """Songs shown by each surface in the last [days] (a station or a list by its kind:
    `station:12` counts as `station`), and how many of them the person shown played
    within WINDOW_DAYS, and played through. Each song counted once a surface a person."""
    return [dict(r) for r in db.all_(
        """with shown as (
               select user_id, split_part(surface, ':', 1) ||
                        case when surface like 'list:%%' or surface like 'recommend:%%'
                                  or surface like 'home:%%'
                             then ':' || split_part(surface, ':', 2) else '' end as surface,
                      track_id, min(at) as at
                 from rec_impressions
                where at > now() - %s * interval '1 day' and track_id is not null
                group by 1, 2, 3
           ), played as (
               select s.surface, s.user_id, s.track_id,
                      bool_or(true) as played,
                      bool_or(l.completed or l.ms_played >= %s) as heard
                 from shown s
                 join listens l on l.user_id = s.user_id and l.track_id = s.track_id
                               and l.started_at >= s.at
                               and l.started_at < s.at + %s * interval '1 day'
                group by 1, 2, 3
           )
           select s.surface, count(*) as shown,
                  count(p.played) as played,
                  count(*) filter (where p.heard) as heard
             from shown s
             left join played p using (surface, user_id, track_id)
            group by 1 order by 2 desc""", (days, HEARD_MS, WINDOW_DAYS))]


def _pct(a: int, b: int) -> str:
    return f"{100 * a / b:5.1f} %" if b else "    – "


def report(days: int = 30) -> str:
    lines = [f"Listens, last {days} days, by where they came from:",
             f"  {'source':<18}{'listens':>8}{'heard':>9}{'skipped':>9}{'people':>8}"]
    for r in by_source(days):
        lines.append(f"  {r['source']:<18}{r['listens']:>8}{_pct(r['heard'], r['listens']):>9}"
                     f"{_pct(r['skipped'], r['listens']):>9}{r['people']:>8}")
    lines += ["", f"Songs shown, last {days} days, and played within {WINDOW_DAYS} days:",
              f"  {'surface':<26}{'shown':>7}{'played':>9}{'heard':>9}"]
    for r in by_surface(days):
        lines.append(f"  {r['surface']:<26}{r['shown']:>7}{_pct(r['played'], r['shown']):>9}"
                     f"{_pct(r['heard'], r['shown']):>9}")
    return "\n".join(lines)
