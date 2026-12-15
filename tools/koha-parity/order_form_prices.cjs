// SPDX-License-Identifier: GPL-3.0-or-later
// Records the prices Koha's order form offers (docs/specs/acquisitions/orders.md, item
// 16): what `updateCosts` in Koha's own `acq.js` fills in for a list price, a currency
// rate, a discount and a quantity. The form runs in the browser, so this runs the file
// from the pinned `reference/koha` under Node with a stand-in for the few jQuery calls
// it makes; no Koha server is involved.
//
// `node tools/koha-parity/order_form_prices.cjs reference/koha > koha-order-form-prices.tsv`
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');

// List price, currency rate, discount, quantity. Among them, prices where the
// browser's floating point cuts a cent below the exact figure (0.70 at 10%).
const inputs = [
  ['33.33', '1', '10', '3'],
  ['100.00', '1', '0', '1'],
  ['20.00', '5.12345', '15', '2'],
  ['59.90', '1', '12.5', '7'],
  ['45.00', '1', '0', '2'],
  ['10.00', '1', '0.5', '1'],
  ['10.00', '1', '1', '1'],
  ['0.70', '1', '10', '5'],
  ['19.99', '1', '0', '1000'],
  ['1234.57', '1', '15', '13'],
  ['7.77', '3.33333', '7.5', '3'],
  ['0.58', '1', '50', '1'],
  ['1.14', '1', '50', '2'],
  ['1.40', '1', '10', '1'],
  ['1.64', '1', '25', '4'],
  ['1.15', '1', '20', '1'],
  ['0.01', '1', '33', '1'],
  ['999.99', '0.19231', '5', '2'],
  ['12.00', '1.23455', '0', '1'],
  ['12.00', '1.23455', '2.5', '1'],
  ['250.00', '5.5', '40', '10'],
  ['3.99', '1', '99.9999', '1'],
  ['0.00', '1', '10', '1'],
  ['17.45', '0.98765', '17.25', '6'],
];

const source = fs.readFileSync(
  path.join(process.argv[2], 'koha-tmpl/intranet-tmpl/prog/js/acq.js'),
  'utf8',
);
let fields = {};
const jquery = (selector) => {
  const key = String(selector).replace(/^#/, '');
  const ignored = () => undefined;
  return {
    val: (value) => (value === undefined ? fields[key] : (fields[key] = value)),
    ready: ignored,
    on: ignored,
    click: ignored,
    change: ignored,
    each: ignored,
    length: 0,
  };
};
const context = { $: jquery, jQuery: jquery, window: {}, document: {}, __: (text) => text };
vm.createContext(context);
vm.runInContext(source, context);

console.log('# Koha acq.js updateCosts, run by tools/koha-parity/order_form_prices.cjs');
console.log('# (docs/specs/acquisitions/orders.md, item 16).');
console.log('# form: list price, rate, discount, quantity, then the rrp, replacementprice,');
console.log('# ecost and total fields as the form fills them.');
for (const [list, rate, discount, quantity] of inputs) {
  fields = { quantity, discount, listprice: list, currency: 'X', currency_rate_X: rate };
  context.updateCosts();
  console.log(
    ['form', list, rate, discount, quantity, fields.rrp, fields.replacementprice, fields.ecost, fields.total].join('\t'),
  );
}
