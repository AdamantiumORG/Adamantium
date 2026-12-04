name: Bug Report
description: Report a bug or unexpected behavior.
title: "[Bug]: "
labels: [T-bug]
body:
  - type: markdown
    attributes:
      value: |
        Thank you for reporting a bug.
        Please provide enough information to reproduce it.

  - type: textarea
    id: description
    attributes:
      label: Description
      description: Clearly describe the problem.
      placeholder: What happened?
    validations:
      required: true

  - type: textarea
    id: reproduction
    attributes:
      label: Steps to Reproduce
      description: Provide minimal steps or code to reproduce the issue.
      placeholder: |
        1. Create a file...
        2. Run the compiler...
        3. Observe the error.
    validations:
      required: true

  - type: textarea
    id: expected
    attributes:
      label: Expected Behavior
      description: What should happen instead?
    validations:
      required: true

  - type: textarea
    id: actual
    attributes:
      label: Actual Behavior
      description: What actually happened?
    validations:
      required: true

  - type: input
    id: version
    attributes:
      label: Adamantium Version
      placeholder: e.g. 0.1.0 or commit hash
    validations:
      required: true

  - type: input
    id: platform
    attributes:
      label: Operating System
      placeholder: e.g. Arch Linux, Windows 11
    validations:
      required: true

  - type: textarea
    id: logs
    attributes:
      label: Logs and Error Output
      description: Paste relevant compiler output.
      render: text
    validations:
      required: false

  - type: checkboxes
    id: checks
    attributes:
      label: Checklist
      options:
        - label: I have searched existing issues for duplicates.
          required: true
        - label: I am using a supported version of Adamantium.
          required: false
