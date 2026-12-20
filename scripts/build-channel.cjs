const manifest = require('../package.json')

module.exports = (env = process.env, version = manifest.version) => {
  if (env.RESONA_TEST_BUILD && !['0', '1'].includes(env.RESONA_TEST_BUILD))
    throw new Error('RESONA_TEST_BUILD must be 0 or 1')
  // Give a downloadable test build its own version without changing the stable manifest.
  if (env.RESONA_TEST_VERSION) {
    if (
      !/^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)-beta\.[1-9]\d*$/.test(env.RESONA_TEST_VERSION)
    )
      throw new Error('RESONA_TEST_VERSION must have the form X.Y.Z-beta.N')
    version = env.RESONA_TEST_VERSION
  }
  const test = version.includes('-') || env.RESONA_TEST_BUILD === '1'
  return {
    version,
    test,
    name: test ? 'resona-test' : manifest.name,
    productName: test ? 'Resona Test' : manifest.productName,
    appId: test ? 'run.devos.resona.test' : 'run.devos.resona',
    icon: test ? 'dist/icon-test' : 'dist/icon',
    output: test ? 'release/test.noindex' : 'release/mac.noindex',
  }
}
