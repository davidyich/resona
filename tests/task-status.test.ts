import { strict as assert } from 'node:assert'
import { test } from 'node:test'
import { nextTaskStatus, statusPatch, taskStatus, validTaskStatuses } from '../desktop/task-status'
import type { Topic } from '../desktop/domain'
const base: Topic = { id: 'one', title: 'Review', type: 'task', at: 0 }
const custom = [
  { id: 'approval', name: 'Approval' },
  { id: 'monitor', name: 'Monitoring' },
]
test('task checkbox cycles through configured statuses and preserves calendar flags', () => {
  let topic = base
  for (const expected of ['active', 'approval', 'monitor', 'done', 'todo']) {
    topic = { ...topic, ...nextTaskStatus(topic, custom) }
    assert.equal(taskStatus(topic, custom), expected)
    assert.equal(!!topic.done, expected === 'done')
    assert.equal(!!topic.inProgress, !['todo', 'done'].includes(expected))
  }
})
test('legacy and removed statuses retain their meaningful progress', () => {
  assert.equal(taskStatus({ done: true }), 'done')
  assert.equal(taskStatus({ inProgress: true }), 'active')
  assert.equal(taskStatus({ status: 'removed', inProgress: true }), 'active')
  assert.deepEqual(statusPatch('todo'), { status: 'todo', done: false, inProgress: undefined })
})
test('custom status preferences reject reserved, duplicate and invalid names', () => {
  assert.equal(validTaskStatuses(custom), true)
  for (const invalid of [
    null,
    [{ id: 'todo', name: 'Todo' }],
    [...custom, custom[0]],
    [{ id: 'x', name: ' ' }],
    [{ id: '', name: 'X' }],
    [
      { id: 'a', name: 'Review' },
      { id: 'b', name: ' review ' },
    ],
  ])
    assert.equal(validTaskStatuses(invalid), false)
})
