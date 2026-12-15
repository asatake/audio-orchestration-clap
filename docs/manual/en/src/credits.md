# License and credits

The plug-in is released under the GNU General Public License v3.0. The full text is in `LICENSE` in the repository; see also `NOTICE` and the `licenses/` folder. The release zips contain the same files.

The HRTFs for binaural mode are embedded as data converted from the SADIE II Database.

- SADIE II Database, KU100 dummy head (D1), file `D1_48K_24bit_256tap_FIR_SOFA.sofa`
- Copyright 2018, University of York. AudioLab, Department of Electronic Engineering, University of York, United Kingdom.
- Licensed under the Apache License, Version 2.0.
- AudioLab & Kearney, G. C. (2024). SADIE II Database (Version 2-2). <https://doi.org/10.5281/zenodo.12092466>
- Armstrong, C., Thresh, L., Murphy, D., & Kearney, G. (2018). A Perceptual Evaluation of Individual and Non-Individual HRTFs: A Case Study of the SADIE II Database. Applied Sciences, 8(11), 2029. <https://doi.org/10.3390/app8112029>

Modifications: azimuths decimated to 5°, each ear converted to minimum phase and truncated to 128 taps with a fade-out, interaural time differences extracted separately, directions reordered to the plug-in's coordinate convention, and stored as 32-bit floats.
