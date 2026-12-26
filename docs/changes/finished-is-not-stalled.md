- A step's **time limit no longer moves a task whose agent has just finished**. If the computer slept between the agent's
  last word and the workflow's next step, the task could be called stalled and sent to the step for late ones, although
  its agent was done. The workflow now follows what the agent said first.
