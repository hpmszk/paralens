export type ExampleTx = {
  label: string;
  description: string;
  hash: string;
};

export const examples: ExampleTx[] = [
  {
    label: "MEV aggregated swap",
    description: "Multi-hop swap with actor != signer",
    hash: "0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18",
  },
  {
    label: "Complex interaction",
    description: "Dust multipool contract activity",
    hash: "0x464c8431499634cddc9c2aad20190448ba3a7ffb93d537089f154086cb6b09da",
  },
  {
    label: "Contract deployment",
    description: "Ring-pair deployment fixture",
    hash: "0x356ffba4ae1b847bf3244d147c8496c2dac691e1198ae91eca46625be3e2a7d6",
  },
];

