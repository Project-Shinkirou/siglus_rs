import assert from 'node:assert/strict'
import { mount } from './adapter.js'

const data = Uint8Array.of(1, 2, 3, 4)
const log = []
const grant = {
  files: [{size:4},{size:1}], paths: ['DATA.PAC','Savedata/SAVE001.DAT'],
  saves: [['Savedata/SAVE001.DAT', Uint8Array.of(9)]],
  readAt(id, start, out) {
    assert.equal(id, 0)
    out.set(data.subarray(start, start + out.length))
    return out.length
  },
  write: (name, bytes) => log.push([name, bytes.slice()]),
  remove: name => log.push([name, null]),
}
const io = mount(grant)
assert.deepEqual(io.siglusReadRange('./data.pac', 1, 2), Uint8Array.of(2, 3))
assert.throws(() => io.siglusReadRange('data.pac', 1, 4))
assert.throws(() => io.siglusReadRange('data.pac', -1, 1))
assert.throws(() => io.siglusReadRange('data.pac', NaN, 1))
assert.throws(() => io.gameFsWrite('savedata/../DATA.PAC', data))
assert.throws(() => io.gameFsWrite('DATA.PAC', data))
assert.throws(() => mount({...grant, paths:['DATA.PAC','data.pac']}))
assert.equal(io.siglusReadFile('savedata/save001.dat')[0], 9)
io.gameFsWrite('./savedata/save001.dat', data)
data[0] = 8
assert.equal(io.siglusReadFile('savedata/save001.dat')[0], 1)
assert.deepEqual(log[0], ['Savedata/SAVE001.DAT', Uint8Array.of(1,2,3,4)])
io.gameFsRemove('SAVEDATA/save001.dat')
assert.equal(io.siglusFileExists('savedata/save001.dat'), false)
assert.deepEqual(log[1], ['Savedata/SAVE001.DAT', null])
assert.equal(mount({...grant, saves:[]}).siglusFileExists('savedata/save001.dat'), false)
assert.deepEqual(io.list(''), ['DATA.PAC'])
