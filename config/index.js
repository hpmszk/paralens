// read from the @labels.csv file and iterate over the rows

const fs = require('fs');
const path = require('path');

const labelsCsv = fs.readFileSync(path.join(__dirname, '..', 'labels.csv'), 'utf8');
const labels = labelsCsv.split('\n').map((row) => row.split(','));

// console.log(labels);
// [
//     [ 'address', 'chainId', 'label', 'nameTag' ],
//     [
//       '"0x0000000000001ff3684f28c67538d4d072c22734"',
//       '1',
//       '"0x-protocol"',
//       '"0x: Allowance Holder"'
//     ],
//     [
//       '"0x01d9f4d104668cdc0b6d13c45dff5e15d58d8f28"',
//       '1',
//       '"0x-protocol"',
//       '"0x: MultiSig 2"'
//     ],
//     ...
// ]

// blacklist of substrings that should cause a label to be removed
const blacklistSubstrings = [
    'airdrop',
    'validated',
    'adidas',
    'adult',
    'advertising',
    'agglayer',
    'research',
    'coin',
    'trader',
    'development',
    'artificial',
    'funder',
    'management',
    'solutions',
    'auction',
    'operator',
    'blocked',
    'builders',
    'charity',
    'users',
    'token',
    'hack',
];

const labelContainsBlacklistedWord = (label) => {
    const lower = label.toLowerCase();
    return blacklistSubstrings.some((word) => lower.includes(word));
};

// only keep non-empty labels that do not contain any blacklisted word
const filteredLabels = labels
    .map((row) => row[2])
    .filter((label) => label && !labelContainsBlacklistedWord(label));

// only keep unique labels
const uniqueLabels = Array.from(new Set(filteredLabels));

console.log('Total labels (including header):', labels.length);
console.log('Filtered labels (non-empty, no blacklisted words):', filteredLabels.length);
console.log('Unique filtered labels:', uniqueLabels.length);