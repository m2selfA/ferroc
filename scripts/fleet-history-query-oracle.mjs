#!/usr/bin/env node
// Independent PUBLIC-test-only history query canonical/Ed25519/X25519/HKDF/AES-GCM oracle.
// No product source import, external package, operational private key or network call.
import fs from 'node:fs';
import assert from 'node:assert/strict';
import crypto from 'node:crypto';
const file=process.argv[2];assert(file,'usage: node scripts/fleet-history-query-oracle.mjs <PUBLIC-test-export.json>');
const x=JSON.parse(fs.readFileSync(file,'utf8'));
assert.equal(x.warning,'PUBLIC cfg(test) ephemeral seeds; never operational keys or target IO evidence');
assert.equal(x.sourceEphemeralPrivateHex,'11'.repeat(32));assert.equal(x.targetEphemeralPrivateHex,'22'.repeat(32));assert([1,2].includes(x.version),'supported PUBLIC-test history version');
const bytes=(a,n)=>{assert(Array.isArray(a)&&a.length===n&&a.every(v=>Number.isInteger(v)&&v>=0&&v<=255));return Buffer.from(a);};
const uuid=s=>{assert.match(s,/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i);return Buffer.from(s.replaceAll('-',''),'hex');};
const u16=v=>{assert(Number.isSafeInteger(v)&&v>=0&&v<65536);const b=Buffer.alloc(2);b.writeUInt16BE(v);return b;};
const u64=v=>{assert(Number.isSafeInteger(v)&&v>=0);const b=Buffer.alloc(8);b.writeBigUInt64BE(BigInt(v));return b;};
const text=s=>{assert(typeof s==='string');const b=Buffer.from(s,'utf8');return Buffer.concat([u16(b.length),b]);};
const dom=s=>Buffer.from(s+'\0','utf8');
const versionDomain=(base,v)=>Buffer.concat([dom(`${base}:v${v}`),u16(v)]);
const digest=(...v)=>crypto.createHash('sha256').update(Buffer.concat(v)).digest();
const eq=(a,b,label)=>assert.deepEqual(a,b,label);
const j=x.originalLocalJob;assert.equal(j.version,2);assert.equal(j.route,'relayOnly');
assert.equal(j.overwrite,false);assert.equal(j.preImageSha256,null);
const request=Buffer.concat([dom('ferroc:fleet:request:v1'),u16(j.version),uuid(j.fleetId),bytes(j.sourceDevice,32),bytes(j.targetDevice,32),text(j.sourcePath),text(j.destinationPath),u64(j.bytesTotal),bytes(j.sha256,32),Buffer.from([0,0,0]),u64(j.deadlineMs)]);
const jobCanonical=Buffer.concat([dom('ferroc:fleet:job:v1'),uuid(j.transferId),uuid(j.fileId),text(j.idempotencyKey),request]);
const jd=digest(jobCanonical);
const o=x.offer,c=x.challenge,context=o.context;
for(const frame of [o,c,x.confirm,x.result]) assert.equal(frame.version,x.version);
eq(uuid(context.fleet),uuid(j.fleetId),'full original job fleet');eq(bytes(context.sourceDevice,32),bytes(j.sourceDevice,32),'original source digest');eq(bytes(context.targetDevice,32),bytes(j.targetDevice,32),'original target digest');eq(uuid(context.transfer),uuid(j.transferId),'original transfer');eq(uuid(context.file),uuid(j.fileId),'original file');eq(bytes(context.jobDigest,32),jd,'independent complete JobSpec digest,not just JobKey');
const offerCanonical=Buffer.concat([versionDomain('ferroc:fleet:history-offer',o.version),uuid(context.fleet),bytes(context.sourceDevice,32),bytes(context.targetDevice,32),uuid(context.transfer),uuid(context.file),jd,uuid(o.requestId),uuid(o.sourceScope),bytes(o.sourceIdentity,32),bytes(o.targetIdentity,32),bytes(o.sourceEphemeral,32)]);
eq(offerCanonical,Buffer.from(x.offerCanonicalHex,'hex'),'Offer canonical bytes');
const od=digest(offerCanonical,bytes(o.signature,64));eq(bytes(c.offerDigest,32),od,'Offer digest with signature');
const challengeCanonical=Buffer.concat([versionDomain('ferroc:fleet:history-challenge',c.version),od,uuid(c.targetScope),bytes(c.nonce,32),bytes(c.targetEphemeral,32)]);
eq(challengeCanonical,Buffer.from(x.challengeCanonicalHex,'hex'),'Challenge canonical bytes');
const cd=digest(challengeCanonical,bytes(c.signature,64));
const ed=s=>crypto.createPublicKey({key:Buffer.concat([Buffer.from('302a300506032b6570032100','hex'),bytes(s,32)]),format:'der',type:'spki'});
const sourcePub=ed(o.sourceIdentity),targetPub=ed(o.targetIdentity);
assert(crypto.verify(null,offerCanonical,sourcePub,bytes(o.signature,64)),'source Ed25519 Offer');
assert(crypto.verify(null,challengeCanonical,targetPub,bytes(c.signature,64)),'target Ed25519 Challenge');
const priv=h=>crypto.createPrivateKey({key:Buffer.concat([Buffer.from('302e020100300506032b656e04220420','hex'),Buffer.from(h,'hex')]),format:'der',type:'pkcs8'});
const xpub=b=>crypto.createPublicKey({key:Buffer.concat([Buffer.from('302a300506032b656e032100','hex'),bytes(b,32)]),format:'der',type:'spki'});
const sourceX=priv(x.sourceEphemeralPrivateHex),targetX=priv(x.targetEphemeralPrivateHex);
eq(crypto.createPublicKey(sourceX).export({format:'der',type:'spki'}).subarray(-32),bytes(o.sourceEphemeral,32),'actual source ephemeral derived from PUBLICseed');
eq(crypto.createPublicKey(targetX).export({format:'der',type:'spki'}).subarray(-32),bytes(c.targetEphemeral,32),'actual target ephemeral derived from PUBLICseed');
const shared=crypto.diffieHellman({privateKey:sourceX,publicKey:xpub(c.targetEphemeral)});
eq(shared,crypto.diffieHellman({privateKey:targetX,publicKey:xpub(o.sourceEphemeral)}),'two actual X25519 directions');assert(!shared.equals(Buffer.alloc(32)));
const salt=x.version===1?Buffer.from('ferroc:fleet:history-query-salt:v1'):versionDomain('ferroc:fleet:history-query-salt',x.version);
const key=n=>Buffer.from(crypto.hkdfSync('sha256',shared,salt,Buffer.concat([x.version===1?dom('ferroc:fleet:history-query-key:v1'):versionDomain('ferroc:fleet:history-query-key',x.version),Buffer.from([n]),od,cd]),32));
const confirmKey=key(1),resultKey=key(2);assert(!confirmKey.equals(resultKey));
const aad=(phase)=>Buffer.concat([versionDomain('ferroc:fleet:history-'+phase,x.version),od,cd]);
const ca=aad('confirm'),ra=aad('result');eq(ca,Buffer.from(x.confirmAadHex,'hex'));eq(ra,Buffer.from(x.resultAadHex,'hex'));
const decrypt=(k,a,b)=>{const d=crypto.createDecipheriv('aes-256-gcm',k,Buffer.alloc(12));d.setAAD(a);d.setAuthTag(b.subarray(-16));return Buffer.concat([d.update(b.subarray(0,-16)),d.final()]);};
const encrypt=(k,a,b)=>{const e=crypto.createCipheriv('aes-256-gcm',k,Buffer.alloc(12));e.setAAD(a);return Buffer.concat([e.update(b),e.final(),e.getAuthTag()]);};
eq(bytes(x.confirm.challengeDigest,32),cd);eq(bytes(x.result.challengeDigest,32),cd);
const cf=Buffer.from(x.confirm.ciphertext),rf=Buffer.from(x.result.ciphertext);
const expectedConfirm=dom(`ferroc:fleet:history-read:v${x.version}`);eq(decrypt(confirmKey,ca,cf),expectedConfirm,'confirm actual plaintext');eq(encrypt(confirmKey,ca,expectedConfirm),cf,'independent PUBLIC-test confirm reencoding');
const plaintext=decrypt(resultKey,ra,rf);
const acceptanceNonce=x.version===2 ? plaintext.subarray(0,32) : Buffer.alloc(0);
const resultPlain=Buffer.from(x.resultPlaintext);
eq(plaintext.subarray(acceptanceNonce.length),resultPlain,'result actual plaintext');
eq(encrypt(resultKey,ra,Buffer.concat([acceptanceNonce,resultPlain])),rf,'independent PUBLIC-test result reencoding');
const body=JSON.parse(resultPlain);
if(x.expectedReceipt){ assert.equal(body.outcome,'targetHistory'); assert.deepEqual(body.value.receipt,x.expectedReceipt); assert.equal(body.value.remoteAckDelivery,'unknown'); }
else assert.deepEqual(body,{outcome:'unresolved',value:'resolverUnavailable'});
const controls=[];
function mustRefuse(name,f){assert.throws(f,undefined,name);controls.push(name);}
function wrongSig(name,body,key,sig){assert.equal(crypto.verify(null,body,key,sig),false,name);controls.push(name);}
wrongSig('wrongOfferRole',offerCanonical,targetPub,bytes(o.signature,64));wrongSig('wrongChallengeRole',challengeCanonical,sourcePub,bytes(c.signature,64));
const changedOffer=Buffer.from(offerCanonical);changedOffer[changedOffer.length-1]^=1;wrongSig('changedOfferCanonical',changedOffer,sourcePub,bytes(o.signature,64));
const changedChallenge=Buffer.from(challengeCanonical);changedChallenge[changedChallenge.length-1]^=1;wrongSig('changedChallengeCanonical',changedChallenge,targetPub,bytes(c.signature,64));
wrongSig('wrongSignatureDomain',Buffer.concat([dom('ferroc:fleet:setup-offer:v1'),offerCanonical]),sourcePub,bytes(o.signature,64));
const changedCipher=Buffer.from(rf);changedCipher[0]^=1;mustRefuse('changedResultCiphertext',()=>decrypt(resultKey,ra,changedCipher));mustRefuse('confirmAsResult',()=>decrypt(resultKey,ra,cf));mustRefuse('resultAsConfirm',()=>decrypt(confirmKey,ca,rf));
const wrongAAD=Buffer.from(ra);wrongAAD[wrongAAD.length-1]^=1;mustRefuse('wrongQueryDigestInAAD',()=>decrypt(resultKey,wrongAAD,rf));
const low=new Array(32).fill(0);low[0]=1;mustRefuse('noncontributoryX25519',()=>crypto.diffieHellman({privateKey:sourceX,publicKey:xpub(low)}));
const changedJob={...j,bytesTotal:j.bytesTotal+1};assert.notEqual(changedJob.bytesTotal,j.bytesTotal);const changedReq=Buffer.concat([dom('ferroc:fleet:request:v1'),u16(j.version),uuid(j.fleetId),bytes(j.sourceDevice,32),bytes(j.targetDevice,32),text(j.sourcePath),text(j.destinationPath),u64(changedJob.bytesTotal),bytes(j.sha256,32),Buffer.from([0,0,0]),u64(j.deadlineMs)]);assert(!digest(Buffer.concat([dom('ferroc:fleet:job:v1'),uuid(j.transferId),uuid(j.fileId),text(j.idempotencyKey),changedReq])).equals(jd));controls.push('sameJobKeyChangedParametersDiffer');
if(x.version===2){
    assert.equal(acceptanceNonce.length,32);eq(acceptanceNonce,Buffer.from(x.acceptanceNonceHex,'hex'),'challenge decrypted from target Result');
    assert(!acceptanceNonce.equals(Buffer.alloc(32)));
    assert.match(x.consumptionProofHex,/^[0-9a-f]{128}$/);
    const proof=Buffer.from(x.consumptionProofHex,'hex');
    const length=Buffer.alloc(4);length.writeUInt32BE(rf.length);
    const resultDigest=digest(versionDomain('ferroc:fleet:history-result-frame',2),cd,length,rf);
    const nonceDigest=digest(acceptanceNonce);
    const acceptance=(version,offer,challenge,result,nonce)=>Buffer.concat([versionDomain('ferroc:fleet:history-result-acceptance',version),offer,challenge,result,nonce]);
    const canonical=acceptance(2,od,cd,resultDigest,nonceDigest);
    assert(crypto.verify(null,canonical,sourcePub,proof),'source signature over accepted v2 result');
    const modified=b=>{const c=Buffer.from(b);c[0]^=1;return c;};
    wrongSig('acceptanceWrongRole',canonical,targetPub,proof);
    wrongSig('acceptanceWrongVersion',acceptance(1,od,cd,resultDigest,nonceDigest),sourcePub,proof);
    wrongSig('acceptanceWrongOffer',acceptance(2,modified(od),cd,resultDigest,nonceDigest),sourcePub,proof);
    wrongSig('acceptanceWrongChallenge',acceptance(2,od,modified(cd),resultDigest,nonceDigest),sourcePub,proof);
    wrongSig('acceptanceWrongResult',acceptance(2,od,cd,modified(resultDigest),nonceDigest),sourcePub,proof);
    wrongSig('acceptanceWrongNonce',acceptance(2,od,cd,resultDigest,digest(modified(acceptanceNonce))),sourcePub,proof);
}else{
    assert.equal(x.consumptionProofHex,undefined);
}
console.log(JSON.stringify({status:'passed-public-test-crypto-oracle',openssl:process.versions.openssl,node:process.version,independentJobSpecDigest:jd.toString('hex'),canonicalMessages:x.version===2?3:2,verifiedEd25519Signatures:x.version===2?3:2,x25519Directions:2,verifiedAEADBodies:2,reencryptedPublicTestBodies:2,negativeControls:controls.length,controls,targetHistoryIOVerified:false,operationalKeysExported:false,scope:'native crypto component oracle,not network/queryresolver/ACKreconciliation'},null,2));
