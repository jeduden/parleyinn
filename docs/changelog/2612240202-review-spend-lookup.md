---
summary: >-
  A review looks up what earlier reviews spent by one artifact name.
---
# Review spend lookup

- Each review of a pull request keeps what it spent in an artifact named
  `review-spend-pr-<N>`, without the workflow run's attempt, and the next
  looks that name up instead of listing every artifact of the repository
  (ENG-37). A review made about 445 requests to GitHub for that list, so
  about ten in an hour used up what GitHub allows and each later one
  failed. Upgrade note: spend kept under the earlier names is no longer
  read, so what each open pull request's reviews spent starts again at
  0 USD once, and a comment's review of a head reviewed before this runs
  its agents again.
