# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub's
[private vulnerability reporting](https://github.com/sharkkyyy10/laplace-daemon/security/advisories/new)
rather than in a public issue. Include the version or commit, the steps to reproduce and, if you
can, a sample input. You should get an acknowledgement within a week.

## Scope

Of particular interest:

- crafted `.ld` files that make `laplace d` or `laplace restore` crash, hang, allocate without bound
  or write outside the requested output path;
- inputs that make the compressor produce a file that does not decompress to the original;
- anything on the site that loads code or data from a third party.

The site processes text locally in the browser; nothing you paste is uploaded.
