// Independent PUBLIC native-resolver export verification. No Rust imports/network.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {createHash,createPublicKey,createPrivateKey,verify,diffieHellman,hkdfSync,createDecipheriv,createCipheriv} from 'node:crypto';
assert.equal(process.argv.length,3,'usage: node scripts/fleet-history-query-result-oracle.mjs <native-test-export.json>');
const v=JSON.parse(fs.readFileSync(process.argv[2],'utf8'));
assert.equal(v.warning,'PUBLIC cfg(test) ephemeral seeds; actual native target SQL settlement, no network or operational keys');
assert.equal(v.version,1);assert.equal(v.sourceEphemeralPrivateHex,'11'.repeat(32));assert.equal(v.targetEphemeralPrivateHex,'22'.repeat(32));
const C=(...parts)=>Buffer.concat(parts),B=(x,n)=>{assert(Array.isArray(x)&&x.length===n&&x.every(v=>Number.isInteger(v)&&v>=0&&v<=255));return Buffer.from(x);};
const D=s=>Buffer.from(s+'\0');const S=(...parts)=>createHash('sha256').update(C(...parts)).digest();
const U=s=>{assert.match(s,/^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$/);return Buffer.from(s.replaceAll('-',''),'hex');};
const u16=x=>{assert(Number.isSafeInteger(x)&&x>=0&&x<65536);const b=Buffer.alloc(2);b.writeUInt16BE(x);return b;};const u64=x=>{assert(Number.isSafeInteger(x)&&x>=0);const b=Buffer.alloc(8);b.writeBigUInt64BE(BigInt(x));return b;};const text=s=>C(u16(Buffer.byteLength(s)),Buffer.from(s));
const j=v.job,o=v.offer,c=v.challenge;assert.equal(j.version,2);assert.equal(j.overwrite,false);assert.equal(j.preImageSha256,null);assert.equal(j.route,'relayOnly');
const request=C(D('ferroc:fleet:request:v1'),u16(j.version),U(j.fleetId),B(j.sourceDevice,32),B(j.targetDevice,32),text(j.sourcePath),text(j.destinationPath),u64(j.bytesTotal),B(j.sha256,32),Buffer.from([0,0,0]),u64(j.deadlineMs));const job=S(D('ferroc:fleet:job:v1'),U(j.transferId),U(j.fileId),text(j.idempotencyKey),request);
assert.equal(o.version,1);assert.equal(c.version,1);const q=o.context;
assert.deepEqual(q,{fleet:j.fleetId,sourceDevice:j.sourceDevice,targetDevice:j.targetDevice,transfer:j.transferId,file:j.fileId,jobDigest:[...job]});
const ob=C(D('ferroc:fleet:history-offer:v1'),u16(1),U(q.fleet),B(q.sourceDevice,32),B(q.targetDevice,32),U(q.transfer),U(q.file),job,U(o.requestId),U(o.sourceScope),B(o.sourceIdentity,32),B(o.targetIdentity,32),B(o.sourceEphemeral,32));assert.equal(ob.toString('hex'),v.offerCanonicalHex);const od=S(ob,B(o.signature,64));assert.deepEqual(od,B(c.offerDigest,32));
const cb=C(D('ferroc:fleet:history-challenge:v1'),u16(1),od,U(c.targetScope),B(c.nonce,32),B(c.targetEphemeral,32));assert.equal(cb.toString('hex'),v.challengeCanonicalHex);const cd=S(cb,B(c.signature,64));
const pub=(prefix,raw)=>createPublicKey({key:C(Buffer.from(prefix,'hex'),raw),type:'spki',format:'der'});const ed=b=>pub('302a300506032b6570032100',B(b,32));
assert(verify(null,ob,ed(o.sourceIdentity),B(o.signature,64)));assert(verify(null,cb,ed(o.targetIdentity),B(c.signature,64)));
const priv=s=>createPrivateKey({key:C(Buffer.from('302e020100300506032b656e04220420','hex'),Buffer.from(s,'hex')),type:'pkcs8',format:'der'});const sx=priv(v.sourceEphemeralPrivateHex),tx=priv(v.targetEphemeralPrivateHex);const xp=b=>pub('302a300506032b656e032100',B(b,32));
assert.deepEqual(createPublicKey(sx).export({format:'der',type:'spki'}).subarray(-32),B(o.sourceEphemeral,32));assert.deepEqual(createPublicKey(tx).export({format:'der',type:'spki'}).subarray(-32),B(c.targetEphemeral,32));
const shared=diffieHellman({privateKey:sx,publicKey:xp(c.targetEphemeral)});assert.deepEqual(shared,diffieHellman({privateKey:tx,publicKey:xp(o.sourceEphemeral)}));assert(!shared.equals(Buffer.alloc(32)));
const key=role=>Buffer.from(hkdfSync('sha256',shared,Buffer.from('ferroc:fleet:history-query-salt:v1'),C(D('ferroc:fleet:history-query-key:v1'),Buffer.from([role]),od,cd),32));
const aad=s=>C(D('ferroc:fleet:history-'+s+':v1'),u16(1),od,cd);const ck=key(1),rk=key(2),ca=aad('confirm'),ra=aad('result');
function open(k,a,b){const d=createDecipheriv('aes-256-gcm',k,Buffer.alloc(12));d.setAAD(a);d.setAuthTag(b.subarray(-16));return C(d.update(b.subarray(0,-16)),d.final());}
function seal(k,a,b){const e=createCipheriv('aes-256-gcm',k,Buffer.alloc(12));e.setAAD(a);return C(e.update(b),e.final(),e.getAuthTag());}
assert.equal(v.confirm.version,1);assert.equal(v.result.version,1);assert.deepEqual(B(v.confirm.challengeDigest,32),cd);assert.deepEqual(B(v.result.challengeDigest,32),cd);
const cf=Buffer.from(v.confirm.ciphertext),rf=Buffer.from(v.result.ciphertext);assert.deepEqual(open(ck,ca,cf),D('ferroc:fleet:history-read:v1'));
const plain=open(rk,ra,rf),reply=JSON.parse(plain);assert.equal(reply.outcome,'targetHistory');assert.deepEqual(reply.value,v.targetLocalHistory);assert.deepEqual(seal(rk,ra,plain),rf);
const h=reply.value;assert.deepEqual(h.jobKey,{fleet:j.fleetId,transfer:j.transferId,file:j.fileId});assert.deepEqual(B(h.jobDigest,32),job);assert.equal(h.phase,'completed');assert.equal(h.targetSettledLocally,true);assert.equal(h.remoteAckDelivery,'unknown');
assert.deepEqual(h.receipt,v.targetSettlementReceipt);assert.deepEqual(h.receipt,v.sqlRowBody.receipt);assert.equal(h.receipt.size,j.bytesTotal);assert.deepEqual(h.receipt.sha256,j.sha256);assert.equal(h.receipt.parentDurability,'unsupported');assert.equal(v.targetBytesSha256,Buffer.from(j.sha256).toString('hex'));
assert.deepEqual(v.databaseBefore,v.databaseAfter);assert.equal(v.sourceDBBeforeSha256,v.sourceDBAfterSha256);assert.equal(v.liveBytes,0);assert.equal(v.liveSlots,0);assert.equal(v.originalCommitAckDelivered,false);
const controls=[];const refusal=(n,f)=>{assert.throws(f,undefined,n);controls.push(n);};const wrongSignature=(n,b,k,s)=>{assert.equal(verify(null,b,k,s),false);controls.push(n);};
wrongSignature('wrongOfferRole',ob,ed(o.targetIdentity),B(o.signature,64));wrongSignature('wrongChallengeRole',cb,ed(o.sourceIdentity),B(c.signature,64));const mutated=Buffer.from(ob);mutated[mutated.length-1]^=1;wrongSignature('changedOffer',mutated,ed(o.sourceIdentity),B(o.signature,64));
const bad=Buffer.from(rf);bad[0]^=1;refusal('changedCiphertext',()=>open(rk,ra,bad));refusal('wrongDirectionKey',()=>open(ck,ra,rf));refusal('wrongAAD',()=>open(rk,ca,rf));
refusal('wrongSQLreceipt',()=>assert.deepEqual({...v.sqlRowBody.receipt,size:j.bytesTotal+1},h.receipt));refusal('wrongJobDigest',()=>assert.deepEqual(Buffer.alloc(32),job));refusal('falseACKdelivered',()=>assert.equal('delivered',h.remoteAckDelivery));refusal('lostDebtComparison',()=>assert.deepEqual({...v.databaseBefore,rows:[]},v.databaseAfter));
console.log(JSON.stringify({status:'passed-native-target-history-crypto-oracle',node:process.version,openssl:process.versions.openssl,canonicalMessages:2,signatures:2,x25519Directions:2,authenticatedBodies:2,resultPlaintext:reply,realSQLReceiptMatched:true,jobDigest:job.toString('hex'),originalAckDelivered:false,negativeControls:controls.length,controls,scope:'PUBLICnativefixtureactualtargetSQL/File→queryAEAD;notremotequery/twohost/lostnetworkACK'},null,2));
