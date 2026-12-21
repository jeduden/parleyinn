---
title: "Appendix B — Invariant coverage"
summary: >-
  Which requirements serve each invariant, generated from the Traces of
  the requirements of §5–§6, plus the requirement count by priority. A
  gate test keeps both in step with the requirements.
---
# Appendix B — Invariant coverage

Generated from the Traces of the requirements of §5–§6. Every invariant is
served by at least one verifiable requirement; NFR and ENG requirements provide
additional coverage not listed here. What each invariant says is in its single
source, [§1.3](invariants.md).

- **I1**: ADM-05, ADM-06, ADM-07, ADM-09, ADM-14, ADM-15, LANE-01, LANE-02,
  LANE-19, LANE-35, LANE-38, OWN-19, OWN-28, PEER-05, RCL-01, RCL-03, RCL-08, REC-01,
  REC-02, REC-03, REC-04, REC-05, REC-06, REC-07, REC-08, REC-09, REC-13,
  REC-14, REC-15, REC-16, REC-17, REC-19, REC-20, REC-22, REC-24, REC-25,
  REC-26, REC-31, REC-27, REC-28, SEC-08, SEC-31, SEC-33, VIEW-01, VIEW-11, VIEW-12
- **I2**: REC-22, REC-23, REC-26, REC-27, REC-28, REC-29, PRV-14, PRV-13,
  PRV-01, PRV-02, PRV-03, PRV-04, PRV-05, PRV-06, PRV-08, PRV-15, PRV-09,
  PRV-10, PRV-11, PRV-12, PRV-16, PRV-17, PRV-18, PIN-01, PIN-02, PIN-05,
  PIN-10, RCL-04, RCL-09, RCL-10, LMK-02, LMK-03, LMK-04, LMK-06, INJ-03,
  INJ-04, INJ-05, INJ-08, INJ-09, INJ-10, CMP-06, ADM-12, ADM-17, MEM-01,
  MEM-02, LANE-03, LANE-04, LANE-05, LANE-08, LANE-34, LANE-36, LANE-37,
  LANE-38, LANE-39, LANE-40, LANE-10, LANE-11, LANE-15, LANE-16, LANE-18,
  LANE-20, LANE-21, LANE-22, LANE-23, LANE-24, LANE-26, LANE-27, LANE-28,
  LANE-29, LANE-30, LANE-32, LANE-33, VIEW-06, VIEW-07, VIEW-15, VIEW-17,
  VIEW-21, VIEW-22, OWN-01, OWN-02, OWN-03, OWN-04, OWN-07, OWN-08, OWN-09,
  OWN-10, OWN-11, OWN-12, OWN-13, OWN-16, OWN-17, OWN-18, OWN-20, OWN-22,
  OWN-23, OWN-24, OWN-25, OWN-26, OWN-27, OWN-28, OWN-29, PEER-07, PEER-09,
  SEC-06, SEC-07, SEC-11, SEC-13, SEC-21, SEC-25, SEC-26, SEC-28, SEC-29,
  SEC-32, OPS-05
- **I3**: INJ-01, INJ-02, INJ-05, LANE-20, LANE-27, LANE-32, LANE-33, PIN-01,
  PIN-03, PIN-05, PIN-06, PIN-08, PIN-10, PIN-11
- **I4**: CMP-04, CMP-08, CMP-09, LANE-08, LANE-34, LANE-36, LANE-39, LANE-41,
  LANE-16, LANE-28, OPS-05, OWN-19, PEER-01, PEER-02, PEER-12, REC-23, REC-27,
  SEC-01, SEC-10, SEC-15, SEC-19, SEC-20, SEC-21, SEC-22, SEC-24, SEC-26,
  SEC-28, SEC-29, VIEW-16, VIEW-17
- **I5**: ADM-07, ADM-14, CMP-07, LMK-04, PEER-11, PIN-03, PRV-07, RCL-06,
  REC-15, REC-17, SEC-12, SEC-14, SEC-30, SEC-31, VIEW-11
- **I6**: REC-05, REC-07, REC-08, REC-18, REC-19, REC-21, REC-23, REC-26,
  REC-27, REC-30, REC-28, REC-29, PRV-14, PRV-07, PRV-12, PRV-16, PRV-17,
  PRV-18, PIN-08, PIN-11, RCL-07, RCL-09, RCL-11, INJ-10, ADM-02, ADM-04,
  ADM-06, ADM-07, ADM-09, ADM-11, ADM-15, ADM-16, OPS-01, OPS-02, OPS-03,
  OPS-04, OPS-06, LANE-02, LANE-06, LANE-08, LANE-34, LANE-36, LANE-37, LANE-38,
  LANE-39, LANE-41, LANE-10, LANE-11, LANE-12, LANE-13, LANE-14, LANE-15,
  LANE-17, LANE-19, LANE-23, LANE-24, LANE-25, LANE-26, LANE-30, LANE-31,
  VIEW-01, VIEW-04, VIEW-05, VIEW-06, VIEW-08, VIEW-09, VIEW-10, VIEW-11,
  VIEW-14, VIEW-16, VIEW-17, VIEW-19, VIEW-20, OWN-02, OWN-05, OWN-06, OWN-08,
  OWN-14, OWN-15, OWN-21, OWN-22, OWN-23, OWN-25, OWN-29, PEER-05, PEER-06,
  PEER-10, PEER-11, PEER-13, SEC-16, SEC-20, SEC-22, SEC-25, SEC-27, SEC-28,
  SEC-30, SEC-31, SEC-32, SEC-33
- **I7**: ADM-01, ADM-02, ADM-03, ADM-04, ADM-10, ADM-13, LANE-28, OWN-10,
  OWN-15, SEC-11, SEC-22, SEC-23, VIEW-18
- **I8**: CMP-07, INJ-05, LANE-02, LANE-17, LANE-18, LANE-23, LANE-24, LANE-25,
  LANE-31, LANE-37, LANE-38, LANE-40, OWN-11, OWN-16, OWN-17, OWN-26, OWN-29,
  PEER-06, PEER-07, PEER-09, PEER-12, PEER-13, PRV-02, PRV-09, PRV-10, PRV-11,
  RCL-05, RCL-10, REC-24, REC-30, SEC-02, SEC-03, SEC-18, SEC-20, SEC-24,
  SEC-25, VIEW-09
- **I9**: ADM-15, CMP-05, INJ-05, INJ-07, OWN-06, OWN-07, OWN-22, PEER-01,
  PEER-03, PEER-04, REC-13, REC-27, REC-28, SEC-04, SEC-05, SEC-16, VIEW-02,
  VIEW-03
- **I10**: REC-03, REC-04, REC-06, REC-10, REC-12, REC-17, REC-18, REC-21,
  REC-24, REC-25, REC-30, REC-31, REC-28, REC-29, PRV-13, PRV-12, PRV-16,
  PRV-17, PRV-18, PIN-04, LMK-01, LMK-05, INJ-06, ADM-08, ADM-09, OWN-22,
  LANE-01,
  LANE-04, LANE-05, LANE-06, LANE-09, LANE-11, LANE-16, LANE-21, LANE-22,
  LANE-23, LANE-25, LANE-26, LANE-28, LANE-31, LANE-32, LANE-33, LANE-34,
  LANE-35, LANE-36, LANE-38, VIEW-03, VIEW-04, VIEW-05, VIEW-08, VIEW-10, VIEW-12,
  VIEW-13, VIEW-19, VIEW-21, VIEW-22, OWN-05, OWN-21, OWN-27, PEER-03, PEER-10,
  SEC-27

## Requirement count

| Priority | Functional and security (§5–§6) | Engineering (§10, §10.5) |
| -------- | ------------------------------- | ------------------------ |
| P0       | 98                              | 38                       |
| P1       | 117                             | 7                        |
| P2       | 41                              | 0                        |
| —        | Non-functional (§7): 15         |                          |
