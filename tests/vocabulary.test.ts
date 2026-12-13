import assert from 'node:assert/strict'
import { test } from 'node:test'
import { validateVocabulary, vocabularyModel, vocabularyReplacer } from '../desktop/vocabulary'

test('dictionary replaces explicit Russian and English variants while preserving punctuation', () => {
  const replace = vocabularyReplacer([
    { term: 'GitHub', aliases: ['гитхаб', 'гит хаб', 'git hub'] },
    { term: 'C++', aliases: ['си плюс плюс', 'c plus plus'] },
    { term: 'React 19', aliases: ['реакт 19'] },
  ])
  assert.equal(
    replace('«ГИТХАБ», (гит  хаб), Git Hub и c plus plus. Реакт 19.'),
    '«GitHub», (GitHub), GitHub и C++. React 19.',
  )
  assert.equal(
    replace('вгитхабе гитхаб2 гитхаб_тест гитхаб-тест Git Hub’s'),
    'вгитхабе гитхаб2 гитхаб_тест гитхаб-тест Git Hub’s',
  )
  assert.equal(replace('гит\nхаб'), 'гит\nхаб')
})

test('dictionary prefers a longer alias and performs replacements in one pass', () => {
  const replace = vocabularyReplacer([
    { term: 'Figma', aliases: ['фигма'] },
    { term: 'Figma Make', aliases: ['фигма мейк'] },
    { term: 'FIG', aliases: ['figma'] },
    { term: 'x$&', aliases: ['x.*'] },
  ])
  assert.equal(replace('фигма мейк, фигма, Figma, x.*!'), 'Figma Make, Figma, FIG, x$&!')
})

test('settings validate vocabulary shape, duplicate aliases and single-line spelling', () => {
  assert.equal(validateVocabulary([]), true)
  assert.equal(validateVocabulary([{ term: 'GitHub', aliases: ['гит хаб'] }]), true)
  assert.equal(validateVocabulary([{ term: 'GitHub', aliases: [] }]), false)
  assert.equal(validateVocabulary([{ term: 'GitHub\nHi', aliases: ['гит хаб'] }]), false)
  assert.equal(validateVocabulary([{ term: 'GitHub', aliases: ['гит  хаб', 'ГИТ ХАБ'] }]), false)
  assert.equal(
    validateVocabulary([
      { term: 'GitHub', aliases: ['hi'] },
      { term: 'Hello', aliases: ['Hi'] },
    ]),
    false,
  )
  assert.equal(vocabularyReplacer(undefined)('already stored'), 'already stored')
})

test('voice samples select only installed local models compatible with the sample language', () => {
  const installed = [
    { id: 'openai', installed: true },
    { id: 'gigaam4', installed: true },
    { id: 'parakeet', installed: true },
    { id: 'whisper', installed: false },
  ]
  assert.equal(vocabularyModel(installed, ['openai', 'gigaam4'], 'ru'), 'gigaam4')
  assert.equal(vocabularyModel(installed, ['gigaam4', 'openai'], 'en'), 'parakeet')
  assert.equal(vocabularyModel(installed.slice(0, 2), ['gigaam4', 'openai'], 'en'), undefined)
})
