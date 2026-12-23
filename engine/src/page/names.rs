//! The names that HTML has for signs, from https://html.spec.whatwg.org/entities.json, each with what it stands for.
/// Names that also count without a semicolon.
pub const OLD: [&str; 106] = [
    "AElig", "AMP", "Aacute", "Acirc", "Agrave", "Aring", "Atilde", "Auml", "COPY", "Ccedil", "ETH", "Eacute", "Ecirc", "Egrave", "Euml", "GT", "Iacute", "Icirc", "Igrave", "Iuml", "LT", "Ntilde",
    "Oacute", "Ocirc", "Ograve", "Oslash", "Otilde", "Ouml", "QUOT", "REG", "THORN", "Uacute", "Ucirc", "Ugrave", "Uuml", "Yacute", "aacute", "acirc", "acute", "aelig", "agrave", "amp", "aring",
    "atilde", "auml", "brvbar", "ccedil", "cedil", "cent", "copy", "curren", "deg", "divide", "eacute", "ecirc", "egrave", "eth", "euml", "frac12", "frac14", "frac34", "gt", "iacute", "icirc",
    "iexcl", "igrave", "iquest", "iuml", "laquo", "lt", "macr", "micro", "middot", "nbsp", "not", "ntilde", "oacute", "ocirc", "ograve", "ordf", "ordm", "oslash", "otilde", "ouml", "para", "plusmn",
    "pound", "quot", "raquo", "reg", "sect", "shy", "sup1", "sup2", "sup3", "szlig", "thorn", "times", "uacute", "ucirc", "ugrave", "uml", "uuml", "yacute", "yen", "yuml",
];
/// Each after a line end, and with a space between the name and the sign.
pub const ALL: &str = "\
\nAElig Æ\nAMP &\nAacute Á\nAbreve Ă\nAcirc Â\nAcy А\nAfr 𝔄\nAgrave À\nAlpha Α\nAmacr Ā\nAnd ⩓\nAogon Ą\nAopf 𝔸\nApplyFunction \u{2061}\nAring Å\nAscr 𝒜\nAssign ≔\nAtilde Ã\nAuml Ä\nBackslash ∖\
\nBarv ⫧\nBarwed ⌆\nBcy Б\nBecause ∵\nBernoullis ℬ\nBeta Β\nBfr 𝔅\nBopf 𝔹\nBreve ˘\nBscr ℬ\nBumpeq ≎\nCHcy Ч\nCOPY ©\nCacute Ć\nCap ⋒\nCapitalDifferentialD ⅅ\nCayleys ℭ\nCcaron Č\nCcedil Ç\nCcirc Ĉ\
\nCconint ∰\nCdot Ċ\nCedilla ¸\nCenterDot ·\nCfr ℭ\nChi Χ\nCircleDot ⊙\nCircleMinus ⊖\nCirclePlus ⊕\nCircleTimes ⊗\nClockwiseContourIntegral ∲\nCloseCurlyDoubleQuote ”\nCloseCurlyQuote ’\nColon ∷\
\nColone ⩴\nCongruent ≡\nConint ∯\nContourIntegral ∮\nCopf ℂ\nCoproduct ∐\nCounterClockwiseContourIntegral ∳\nCross ⨯\nCscr 𝒞\nCup ⋓\nCupCap ≍\nDD ⅅ\nDDotrahd ⤑\nDJcy Ђ\nDScy Ѕ\nDZcy Џ\nDagger ‡\
\nDarr ↡\nDashv ⫤\nDcaron Ď\nDcy Д\nDel ∇\nDelta Δ\nDfr 𝔇\nDiacriticalAcute ´\nDiacriticalDot ˙\nDiacriticalDoubleAcute ˝\nDiacriticalGrave `\nDiacriticalTilde ˜\nDiamond ⋄\nDifferentialD ⅆ\nDopf 𝔻\
\nDot ¨\nDotDot ⃜\nDotEqual ≐\nDoubleContourIntegral ∯\nDoubleDot ¨\nDoubleDownArrow ⇓\nDoubleLeftArrow ⇐\nDoubleLeftRightArrow ⇔\nDoubleLeftTee ⫤\nDoubleLongLeftArrow ⟸\nDoubleLongLeftRightArrow ⟺\
\nDoubleLongRightArrow ⟹\nDoubleRightArrow ⇒\nDoubleRightTee ⊨\nDoubleUpArrow ⇑\nDoubleUpDownArrow ⇕\nDoubleVerticalBar ∥\nDownArrow ↓\nDownArrowBar ⤓\nDownArrowUpArrow ⇵\nDownBreve ̑\
\nDownLeftRightVector ⥐\nDownLeftTeeVector ⥞\nDownLeftVector ↽\nDownLeftVectorBar ⥖\nDownRightTeeVector ⥟\nDownRightVector ⇁\nDownRightVectorBar ⥗\nDownTee ⊤\nDownTeeArrow ↧\nDownarrow ⇓\nDscr 𝒟\
\nDstrok Đ\nENG Ŋ\nETH Ð\nEacute É\nEcaron Ě\nEcirc Ê\nEcy Э\nEdot Ė\nEfr 𝔈\nEgrave È\nElement ∈\nEmacr Ē\nEmptySmallSquare ◻\nEmptyVerySmallSquare ▫\nEogon Ę\nEopf 𝔼\nEpsilon Ε\nEqual ⩵\nEqualTilde ≂\
\nEquilibrium ⇌\nEscr ℰ\nEsim ⩳\nEta Η\nEuml Ë\nExists ∃\nExponentialE ⅇ\nFcy Ф\nFfr 𝔉\nFilledSmallSquare ◼\nFilledVerySmallSquare ▪\nFopf 𝔽\nForAll ∀\nFouriertrf ℱ\nFscr ℱ\nGJcy Ѓ\nGT >\nGamma Γ\
\nGammad Ϝ\nGbreve Ğ\nGcedil Ģ\nGcirc Ĝ\nGcy Г\nGdot Ġ\nGfr 𝔊\nGg ⋙\nGopf 𝔾\nGreaterEqual ≥\nGreaterEqualLess ⋛\nGreaterFullEqual ≧\nGreaterGreater ⪢\nGreaterLess ≷\nGreaterSlantEqual ⩾\
\nGreaterTilde ≳\nGscr 𝒢\nGt ≫\nHARDcy Ъ\nHacek ˇ\nHat ^\nHcirc Ĥ\nHfr ℌ\nHilbertSpace ℋ\nHopf ℍ\nHorizontalLine ─\nHscr ℋ\nHstrok Ħ\nHumpDownHump ≎\nHumpEqual ≏\nIEcy Е\nIJlig Ĳ\nIOcy Ё\nIacute Í\
\nIcirc Î\nIcy И\nIdot İ\nIfr ℑ\nIgrave Ì\nIm ℑ\nImacr Ī\nImaginaryI ⅈ\nImplies ⇒\nInt ∬\nIntegral ∫\nIntersection ⋂\nInvisibleComma \u{2063}\nInvisibleTimes \u{2062}\nIogon Į\nIopf 𝕀\nIota Ι\nIscr ℐ\
\nItilde Ĩ\nIukcy І\nIuml Ï\nJcirc Ĵ\nJcy Й\nJfr 𝔍\nJopf 𝕁\nJscr 𝒥\nJsercy Ј\nJukcy Є\nKHcy Х\nKJcy Ќ\nKappa Κ\nKcedil Ķ\nKcy К\nKfr 𝔎\nKopf 𝕂\nKscr 𝒦\nLJcy Љ\nLT <\nLacute Ĺ\nLambda Λ\nLang ⟪\
\nLaplacetrf ℒ\nLarr ↞\nLcaron Ľ\nLcedil Ļ\nLcy Л\nLeftAngleBracket ⟨\nLeftArrow ←\nLeftArrowBar ⇤\nLeftArrowRightArrow ⇆\nLeftCeiling ⌈\nLeftDoubleBracket ⟦\nLeftDownTeeVector ⥡\nLeftDownVector ⇃\
\nLeftDownVectorBar ⥙\nLeftFloor ⌊\nLeftRightArrow ↔\nLeftRightVector ⥎\nLeftTee ⊣\nLeftTeeArrow ↤\nLeftTeeVector ⥚\nLeftTriangle ⊲\nLeftTriangleBar ⧏\nLeftTriangleEqual ⊴\nLeftUpDownVector ⥑\
\nLeftUpTeeVector ⥠\nLeftUpVector ↿\nLeftUpVectorBar ⥘\nLeftVector ↼\nLeftVectorBar ⥒\nLeftarrow ⇐\nLeftrightarrow ⇔\nLessEqualGreater ⋚\nLessFullEqual ≦\nLessGreater ≶\nLessLess ⪡\nLessSlantEqual ⩽\
\nLessTilde ≲\nLfr 𝔏\nLl ⋘\nLleftarrow ⇚\nLmidot Ŀ\nLongLeftArrow ⟵\nLongLeftRightArrow ⟷\nLongRightArrow ⟶\nLongleftarrow ⟸\nLongleftrightarrow ⟺\nLongrightarrow ⟹\nLopf 𝕃\nLowerLeftArrow ↙\
\nLowerRightArrow ↘\nLscr ℒ\nLsh ↰\nLstrok Ł\nLt ≪\nMap ⤅\nMcy М\nMediumSpace \u{205f}\nMellintrf ℳ\nMfr 𝔐\nMinusPlus ∓\nMopf 𝕄\nMscr ℳ\nMu Μ\nNJcy Њ\nNacute Ń\nNcaron Ň\nNcedil Ņ\nNcy Н\
\nNegativeMediumSpace \u{200b}\nNegativeThickSpace \u{200b}\nNegativeThinSpace \u{200b}\nNegativeVeryThinSpace \u{200b}\nNestedGreaterGreater ≫\nNestedLessLess ≪\nNewLine \u{a}\nNfr 𝔑\
\nNoBreak \u{2060}\nNonBreakingSpace \u{a0}\nNopf ℕ\nNot ⫬\nNotCongruent ≢\nNotCupCap ≭\nNotDoubleVerticalBar ∦\nNotElement ∉\nNotEqual ≠\nNotEqualTilde ≂̸\nNotExists ∄\nNotGreater ≯\
\nNotGreaterEqual ≱\nNotGreaterFullEqual ≧̸\nNotGreaterGreater ≫̸\nNotGreaterLess ≹\nNotGreaterSlantEqual ⩾̸\nNotGreaterTilde ≵\nNotHumpDownHump ≎̸\nNotHumpEqual ≏̸\nNotLeftTriangle ⋪\
\nNotLeftTriangleBar ⧏̸\nNotLeftTriangleEqual ⋬\nNotLess ≮\nNotLessEqual ≰\nNotLessGreater ≸\nNotLessLess ≪̸\nNotLessSlantEqual ⩽̸\nNotLessTilde ≴\nNotNestedGreaterGreater ⪢̸\nNotNestedLessLess ⪡̸\
\nNotPrecedes ⊀\nNotPrecedesEqual ⪯̸\nNotPrecedesSlantEqual ⋠\nNotReverseElement ∌\nNotRightTriangle ⋫\nNotRightTriangleBar ⧐̸\nNotRightTriangleEqual ⋭\nNotSquareSubset ⊏̸\nNotSquareSubsetEqual ⋢\
\nNotSquareSuperset ⊐̸\nNotSquareSupersetEqual ⋣\nNotSubset ⊂⃒\nNotSubsetEqual ⊈\nNotSucceeds ⊁\nNotSucceedsEqual ⪰̸\nNotSucceedsSlantEqual ⋡\nNotSucceedsTilde ≿̸\nNotSuperset ⊃⃒\nNotSupersetEqual ⊉\
\nNotTilde ≁\nNotTildeEqual ≄\nNotTildeFullEqual ≇\nNotTildeTilde ≉\nNotVerticalBar ∤\nNscr 𝒩\nNtilde Ñ\nNu Ν\nOElig Œ\nOacute Ó\nOcirc Ô\nOcy О\nOdblac Ő\nOfr 𝔒\nOgrave Ò\nOmacr Ō\nOmega Ω\nOmicron Ο\
\nOopf 𝕆\nOpenCurlyDoubleQuote “\nOpenCurlyQuote ‘\nOr ⩔\nOscr 𝒪\nOslash Ø\nOtilde Õ\nOtimes ⨷\nOuml Ö\nOverBar ‾\nOverBrace ⏞\nOverBracket ⎴\nOverParenthesis ⏜\nPartialD ∂\nPcy П\nPfr 𝔓\nPhi Φ\nPi Π\
\nPlusMinus ±\nPoincareplane ℌ\nPopf ℙ\nPr ⪻\nPrecedes ≺\nPrecedesEqual ⪯\nPrecedesSlantEqual ≼\nPrecedesTilde ≾\nPrime ″\nProduct ∏\nProportion ∷\nProportional ∝\nPscr 𝒫\nPsi Ψ\nQUOT \u{22}\nQfr 𝔔\
\nQopf ℚ\nQscr 𝒬\nRBarr ⤐\nREG ®\nRacute Ŕ\nRang ⟫\nRarr ↠\nRarrtl ⤖\nRcaron Ř\nRcedil Ŗ\nRcy Р\nRe ℜ\nReverseElement ∋\nReverseEquilibrium ⇋\nReverseUpEquilibrium ⥯\nRfr ℜ\nRho Ρ\nRightAngleBracket ⟩\
\nRightArrow →\nRightArrowBar ⇥\nRightArrowLeftArrow ⇄\nRightCeiling ⌉\nRightDoubleBracket ⟧\nRightDownTeeVector ⥝\nRightDownVector ⇂\nRightDownVectorBar ⥕\nRightFloor ⌋\nRightTee ⊢\nRightTeeArrow ↦\
\nRightTeeVector ⥛\nRightTriangle ⊳\nRightTriangleBar ⧐\nRightTriangleEqual ⊵\nRightUpDownVector ⥏\nRightUpTeeVector ⥜\nRightUpVector ↾\nRightUpVectorBar ⥔\nRightVector ⇀\nRightVectorBar ⥓\
\nRightarrow ⇒\nRopf ℝ\nRoundImplies ⥰\nRrightarrow ⇛\nRscr ℛ\nRsh ↱\nRuleDelayed ⧴\nSHCHcy Щ\nSHcy Ш\nSOFTcy Ь\nSacute Ś\nSc ⪼\nScaron Š\nScedil Ş\nScirc Ŝ\nScy С\nSfr 𝔖\nShortDownArrow ↓\
\nShortLeftArrow ←\nShortRightArrow →\nShortUpArrow ↑\nSigma Σ\nSmallCircle ∘\nSopf 𝕊\nSqrt √\nSquare □\nSquareIntersection ⊓\nSquareSubset ⊏\nSquareSubsetEqual ⊑\nSquareSuperset ⊐\
\nSquareSupersetEqual ⊒\nSquareUnion ⊔\nSscr 𝒮\nStar ⋆\nSub ⋐\nSubset ⋐\nSubsetEqual ⊆\nSucceeds ≻\nSucceedsEqual ⪰\nSucceedsSlantEqual ≽\nSucceedsTilde ≿\nSuchThat ∋\nSum ∑\nSup ⋑\nSuperset ⊃\
\nSupersetEqual ⊇\nSupset ⋑\nTHORN Þ\nTRADE ™\nTSHcy Ћ\nTScy Ц\nTab \u{9}\nTau Τ\nTcaron Ť\nTcedil Ţ\nTcy Т\nTfr 𝔗\nTherefore ∴\nTheta Θ\nThickSpace \u{205f}\u{200a}\nThinSpace \u{2009}\nTilde ∼\
\nTildeEqual ≃\nTildeFullEqual ≅\nTildeTilde ≈\nTopf 𝕋\nTripleDot ⃛\nTscr 𝒯\nTstrok Ŧ\nUacute Ú\nUarr ↟\nUarrocir ⥉\nUbrcy Ў\nUbreve Ŭ\nUcirc Û\nUcy У\nUdblac Ű\nUfr 𝔘\nUgrave Ù\nUmacr Ū\nUnderBar _\
\nUnderBrace ⏟\nUnderBracket ⎵\nUnderParenthesis ⏝\nUnion ⋃\nUnionPlus ⊎\nUogon Ų\nUopf 𝕌\nUpArrow ↑\nUpArrowBar ⤒\nUpArrowDownArrow ⇅\nUpDownArrow ↕\nUpEquilibrium ⥮\nUpTee ⊥\nUpTeeArrow ↥\nUparrow ⇑\
\nUpdownarrow ⇕\nUpperLeftArrow ↖\nUpperRightArrow ↗\nUpsi ϒ\nUpsilon Υ\nUring Ů\nUscr 𝒰\nUtilde Ũ\nUuml Ü\nVDash ⊫\nVbar ⫫\nVcy В\nVdash ⊩\nVdashl ⫦\nVee ⋁\nVerbar ‖\nVert ‖\nVerticalBar ∣\
\nVerticalLine |\nVerticalSeparator ❘\nVerticalTilde ≀\nVeryThinSpace \u{200a}\nVfr 𝔙\nVopf 𝕍\nVscr 𝒱\nVvdash ⊪\nWcirc Ŵ\nWedge ⋀\nWfr 𝔚\nWopf 𝕎\nWscr 𝒲\nXfr 𝔛\nXi Ξ\nXopf 𝕏\nXscr 𝒳\nYAcy Я\nYIcy Ї\
\nYUcy Ю\nYacute Ý\nYcirc Ŷ\nYcy Ы\nYfr 𝔜\nYopf 𝕐\nYscr 𝒴\nYuml Ÿ\nZHcy Ж\nZacute Ź\nZcaron Ž\nZcy З\nZdot Ż\nZeroWidthSpace \u{200b}\nZeta Ζ\nZfr ℨ\nZopf ℤ\nZscr 𝒵\naacute á\nabreve ă\nac ∾\nacE ∾̳\
\nacd ∿\nacirc â\nacute ´\nacy а\naelig æ\naf \u{2061}\nafr 𝔞\nagrave à\nalefsym ℵ\naleph ℵ\nalpha α\namacr ā\namalg ⨿\namp &\nand ∧\nandand ⩕\nandd ⩜\nandslope ⩘\nandv ⩚\nang ∠\nange ⦤\nangle ∠\
\nangmsd ∡\nangmsdaa ⦨\nangmsdab ⦩\nangmsdac ⦪\nangmsdad ⦫\nangmsdae ⦬\nangmsdaf ⦭\nangmsdag ⦮\nangmsdah ⦯\nangrt ∟\nangrtvb ⊾\nangrtvbd ⦝\nangsph ∢\nangst Å\nangzarr ⍼\naogon ą\naopf 𝕒\nap ≈\napE ⩰\
\napacir ⩯\nape ≊\napid ≋\napos '\napprox ≈\napproxeq ≊\naring å\nascr 𝒶\nast *\nasymp ≈\nasympeq ≍\natilde ã\nauml ä\nawconint ∳\nawint ⨑\nbNot ⫭\nbackcong ≌\nbackepsilon ϶\nbackprime ‵\nbacksim ∽\
\nbacksimeq ⋍\nbarvee ⊽\nbarwed ⌅\nbarwedge ⌅\nbbrk ⎵\nbbrktbrk ⎶\nbcong ≌\nbcy б\nbdquo „\nbecaus ∵\nbecause ∵\nbemptyv ⦰\nbepsi ϶\nbernou ℬ\nbeta β\nbeth ℶ\nbetween ≬\nbfr 𝔟\nbigcap ⋂\nbigcirc ◯\
\nbigcup ⋃\nbigodot ⨀\nbigoplus ⨁\nbigotimes ⨂\nbigsqcup ⨆\nbigstar ★\nbigtriangledown ▽\nbigtriangleup △\nbiguplus ⨄\nbigvee ⋁\nbigwedge ⋀\nbkarow ⤍\nblacklozenge ⧫\nblacksquare ▪\nblacktriangle ▴\
\nblacktriangledown ▾\nblacktriangleleft ◂\nblacktriangleright ▸\nblank ␣\nblk12 ▒\nblk14 ░\nblk34 ▓\nblock █\nbne =⃥\nbnequiv ≡⃥\nbnot ⌐\nbopf 𝕓\nbot ⊥\nbottom ⊥\nbowtie ⋈\nboxDL ╗\nboxDR ╔\nboxDl ╖\
\nboxDr ╓\nboxH ═\nboxHD ╦\nboxHU ╩\nboxHd ╤\nboxHu ╧\nboxUL ╝\nboxUR ╚\nboxUl ╜\nboxUr ╙\nboxV ║\nboxVH ╬\nboxVL ╣\nboxVR ╠\nboxVh ╫\nboxVl ╢\nboxVr ╟\nboxbox ⧉\nboxdL ╕\nboxdR ╒\nboxdl ┐\nboxdr ┌\
\nboxh ─\nboxhD ╥\nboxhU ╨\nboxhd ┬\nboxhu ┴\nboxminus ⊟\nboxplus ⊞\nboxtimes ⊠\nboxuL ╛\nboxuR ╘\nboxul ┘\nboxur └\nboxv │\nboxvH ╪\nboxvL ╡\nboxvR ╞\nboxvh ┼\nboxvl ┤\nboxvr ├\nbprime ‵\nbreve ˘\
\nbrvbar ¦\nbscr 𝒷\nbsemi ⁏\nbsim ∽\nbsime ⋍\nbsol \u{5c}\nbsolb ⧅\nbsolhsub ⟈\nbull •\nbullet •\nbump ≎\nbumpE ⪮\nbumpe ≏\nbumpeq ≏\ncacute ć\ncap ∩\ncapand ⩄\ncapbrcup ⩉\ncapcap ⩋\ncapcup ⩇\
\ncapdot ⩀\ncaps ∩︀\ncaret ⁁\ncaron ˇ\nccaps ⩍\nccaron č\nccedil ç\nccirc ĉ\nccups ⩌\nccupssm ⩐\ncdot ċ\ncedil ¸\ncemptyv ⦲\ncent ¢\ncenterdot ·\ncfr 𝔠\nchcy ч\ncheck ✓\ncheckmark ✓\nchi χ\ncir ○\
\ncirE ⧃\ncirc ˆ\ncirceq ≗\ncirclearrowleft ↺\ncirclearrowright ↻\ncircledR ®\ncircledS Ⓢ\ncircledast ⊛\ncircledcirc ⊚\ncircleddash ⊝\ncire ≗\ncirfnint ⨐\ncirmid ⫯\ncirscir ⧂\nclubs ♣\nclubsuit ♣\
\ncolon :\ncolone ≔\ncoloneq ≔\ncomma ,\ncommat @\ncomp ∁\ncompfn ∘\ncomplement ∁\ncomplexes ℂ\ncong ≅\ncongdot ⩭\nconint ∮\ncopf 𝕔\ncoprod ∐\ncopy ©\ncopysr ℗\ncrarr ↵\ncross ✗\ncscr 𝒸\ncsub ⫏\
\ncsube ⫑\ncsup ⫐\ncsupe ⫒\nctdot ⋯\ncudarrl ⤸\ncudarrr ⤵\ncuepr ⋞\ncuesc ⋟\ncularr ↶\ncularrp ⤽\ncup ∪\ncupbrcap ⩈\ncupcap ⩆\ncupcup ⩊\ncupdot ⊍\ncupor ⩅\ncups ∪︀\ncurarr ↷\ncurarrm ⤼\ncurlyeqprec ⋞\
\ncurlyeqsucc ⋟\ncurlyvee ⋎\ncurlywedge ⋏\ncurren ¤\ncurvearrowleft ↶\ncurvearrowright ↷\ncuvee ⋎\ncuwed ⋏\ncwconint ∲\ncwint ∱\ncylcty ⌭\ndArr ⇓\ndHar ⥥\ndagger †\ndaleth ℸ\ndarr ↓\ndash ‐\ndashv ⊣\
\ndbkarow ⤏\ndblac ˝\ndcaron ď\ndcy д\ndd ⅆ\nddagger ‡\nddarr ⇊\nddotseq ⩷\ndeg °\ndelta δ\ndemptyv ⦱\ndfisht ⥿\ndfr 𝔡\ndharl ⇃\ndharr ⇂\ndiam ⋄\ndiamond ⋄\ndiamondsuit ♦\ndiams ♦\ndie ¨\ndigamma ϝ\
\ndisin ⋲\ndiv ÷\ndivide ÷\ndivideontimes ⋇\ndivonx ⋇\ndjcy ђ\ndlcorn ⌞\ndlcrop ⌍\ndollar $\ndopf 𝕕\ndot ˙\ndoteq ≐\ndoteqdot ≑\ndotminus ∸\ndotplus ∔\ndotsquare ⊡\ndoublebarwedge ⌆\ndownarrow ↓\
\ndowndownarrows ⇊\ndownharpoonleft ⇃\ndownharpoonright ⇂\ndrbkarow ⤐\ndrcorn ⌟\ndrcrop ⌌\ndscr 𝒹\ndscy ѕ\ndsol ⧶\ndstrok đ\ndtdot ⋱\ndtri ▿\ndtrif ▾\nduarr ⇵\nduhar ⥯\ndwangle ⦦\ndzcy џ\ndzigrarr ⟿\
\neDDot ⩷\neDot ≑\neacute é\neaster ⩮\necaron ě\necir ≖\necirc ê\necolon ≕\necy э\nedot ė\nee ⅇ\nefDot ≒\nefr 𝔢\neg ⪚\negrave è\negs ⪖\negsdot ⪘\nel ⪙\nelinters ⏧\nell ℓ\nels ⪕\nelsdot ⪗\nemacr ē\
\nempty ∅\nemptyset ∅\nemptyv ∅\nemsp \u{2003}\nemsp13 \u{2004}\nemsp14 \u{2005}\neng ŋ\nensp \u{2002}\neogon ę\neopf 𝕖\nepar ⋕\neparsl ⧣\neplus ⩱\nepsi ε\nepsilon ε\nepsiv ϵ\neqcirc ≖\neqcolon ≕\
\neqsim ≂\neqslantgtr ⪖\neqslantless ⪕\nequals =\nequest ≟\nequiv ≡\nequivDD ⩸\neqvparsl ⧥\nerDot ≓\nerarr ⥱\nescr ℯ\nesdot ≐\nesim ≂\neta η\neth ð\neuml ë\neuro €\nexcl !\nexist ∃\nexpectation ℰ\
\nexponentiale ⅇ\nfallingdotseq ≒\nfcy ф\nfemale ♀\nffilig ﬃ\nfflig ﬀ\nffllig ﬄ\nffr 𝔣\nfilig ﬁ\nfjlig fj\nflat ♭\nfllig ﬂ\nfltns ▱\nfnof ƒ\nfopf 𝕗\nforall ∀\nfork ⋔\nforkv ⫙\nfpartint ⨍\nfrac12 ½\
\nfrac13 ⅓\nfrac14 ¼\nfrac15 ⅕\nfrac16 ⅙\nfrac18 ⅛\nfrac23 ⅔\nfrac25 ⅖\nfrac34 ¾\nfrac35 ⅗\nfrac38 ⅜\nfrac45 ⅘\nfrac56 ⅚\nfrac58 ⅝\nfrac78 ⅞\nfrasl ⁄\nfrown ⌢\nfscr 𝒻\ngE ≧\ngEl ⪌\ngacute ǵ\ngamma γ\
\ngammad ϝ\ngap ⪆\ngbreve ğ\ngcirc ĝ\ngcy г\ngdot ġ\nge ≥\ngel ⋛\ngeq ≥\ngeqq ≧\ngeqslant ⩾\nges ⩾\ngescc ⪩\ngesdot ⪀\ngesdoto ⪂\ngesdotol ⪄\ngesl ⋛︀\ngesles ⪔\ngfr 𝔤\ngg ≫\nggg ⋙\ngimel ℷ\ngjcy ѓ\
\ngl ≷\nglE ⪒\ngla ⪥\nglj ⪤\ngnE ≩\ngnap ⪊\ngnapprox ⪊\ngne ⪈\ngneq ⪈\ngneqq ≩\ngnsim ⋧\ngopf 𝕘\ngrave `\ngscr ℊ\ngsim ≳\ngsime ⪎\ngsiml ⪐\ngt >\ngtcc ⪧\ngtcir ⩺\ngtdot ⋗\ngtlPar ⦕\ngtquest ⩼\
\ngtrapprox ⪆\ngtrarr ⥸\ngtrdot ⋗\ngtreqless ⋛\ngtreqqless ⪌\ngtrless ≷\ngtrsim ≳\ngvertneqq ≩︀\ngvnE ≩︀\nhArr ⇔\nhairsp \u{200a}\nhalf ½\nhamilt ℋ\nhardcy ъ\nharr ↔\nharrcir ⥈\nharrw ↭\nhbar ℏ\
\nhcirc ĥ\nhearts ♥\nheartsuit ♥\nhellip …\nhercon ⊹\nhfr 𝔥\nhksearow ⤥\nhkswarow ⤦\nhoarr ⇿\nhomtht ∻\nhookleftarrow ↩\nhookrightarrow ↪\nhopf 𝕙\nhorbar ―\nhscr 𝒽\nhslash ℏ\nhstrok ħ\nhybull ⁃\
\nhyphen ‐\niacute í\nic \u{2063}\nicirc î\nicy и\niecy е\niexcl ¡\niff ⇔\nifr 𝔦\nigrave ì\nii ⅈ\niiiint ⨌\niiint ∭\niinfin ⧜\niiota ℩\nijlig ĳ\nimacr ī\nimage ℑ\nimagline ℐ\nimagpart ℑ\nimath ı\
\nimof ⊷\nimped Ƶ\nin ∈\nincare ℅\ninfin ∞\ninfintie ⧝\ninodot ı\nint ∫\nintcal ⊺\nintegers ℤ\nintercal ⊺\nintlarhk ⨗\nintprod ⨼\niocy ё\niogon į\niopf 𝕚\niota ι\niprod ⨼\niquest ¿\niscr 𝒾\nisin ∈\
\nisinE ⋹\nisindot ⋵\nisins ⋴\nisinsv ⋳\nisinv ∈\nit \u{2062}\nitilde ĩ\niukcy і\niuml ï\njcirc ĵ\njcy й\njfr 𝔧\njmath ȷ\njopf 𝕛\njscr 𝒿\njsercy ј\njukcy є\nkappa κ\nkappav ϰ\nkcedil ķ\nkcy к\nkfr 𝔨\
\nkgreen ĸ\nkhcy х\nkjcy ќ\nkopf 𝕜\nkscr 𝓀\nlAarr ⇚\nlArr ⇐\nlAtail ⤛\nlBarr ⤎\nlE ≦\nlEg ⪋\nlHar ⥢\nlacute ĺ\nlaemptyv ⦴\nlagran ℒ\nlambda λ\nlang ⟨\nlangd ⦑\nlangle ⟨\nlap ⪅\nlaquo «\nlarr ←\
\nlarrb ⇤\nlarrbfs ⤟\nlarrfs ⤝\nlarrhk ↩\nlarrlp ↫\nlarrpl ⤹\nlarrsim ⥳\nlarrtl ↢\nlat ⪫\nlatail ⤙\nlate ⪭\nlates ⪭︀\nlbarr ⤌\nlbbrk ❲\nlbrace {\nlbrack [\nlbrke ⦋\nlbrksld ⦏\nlbrkslu ⦍\nlcaron ľ\
\nlcedil ļ\nlceil ⌈\nlcub {\nlcy л\nldca ⤶\nldquo “\nldquor „\nldrdhar ⥧\nldrushar ⥋\nldsh ↲\nle ≤\nleftarrow ←\nleftarrowtail ↢\nleftharpoondown ↽\nleftharpoonup ↼\nleftleftarrows ⇇\nleftrightarrow ↔\
\nleftrightarrows ⇆\nleftrightharpoons ⇋\nleftrightsquigarrow ↭\nleftthreetimes ⋋\nleg ⋚\nleq ≤\nleqq ≦\nleqslant ⩽\nles ⩽\nlescc ⪨\nlesdot ⩿\nlesdoto ⪁\nlesdotor ⪃\nlesg ⋚︀\nlesges ⪓\nlessapprox ⪅\
\nlessdot ⋖\nlesseqgtr ⋚\nlesseqqgtr ⪋\nlessgtr ≶\nlesssim ≲\nlfisht ⥼\nlfloor ⌊\nlfr 𝔩\nlg ≶\nlgE ⪑\nlhard ↽\nlharu ↼\nlharul ⥪\nlhblk ▄\nljcy љ\nll ≪\nllarr ⇇\nllcorner ⌞\nllhard ⥫\nlltri ◺\
\nlmidot ŀ\nlmoust ⎰\nlmoustache ⎰\nlnE ≨\nlnap ⪉\nlnapprox ⪉\nlne ⪇\nlneq ⪇\nlneqq ≨\nlnsim ⋦\nloang ⟬\nloarr ⇽\nlobrk ⟦\nlongleftarrow ⟵\nlongleftrightarrow ⟷\nlongmapsto ⟼\nlongrightarrow ⟶\
\nlooparrowleft ↫\nlooparrowright ↬\nlopar ⦅\nlopf 𝕝\nloplus ⨭\nlotimes ⨴\nlowast ∗\nlowbar _\nloz ◊\nlozenge ◊\nlozf ⧫\nlpar (\nlparlt ⦓\nlrarr ⇆\nlrcorner ⌟\nlrhar ⇋\nlrhard ⥭\nlrm \u{200e}\nlrtri ⊿\
\nlsaquo ‹\nlscr 𝓁\nlsh ↰\nlsim ≲\nlsime ⪍\nlsimg ⪏\nlsqb [\nlsquo ‘\nlsquor ‚\nlstrok ł\nlt <\nltcc ⪦\nltcir ⩹\nltdot ⋖\nlthree ⋋\nltimes ⋉\nltlarr ⥶\nltquest ⩻\nltrPar ⦖\nltri ◃\nltrie ⊴\nltrif ◂\
\nlurdshar ⥊\nluruhar ⥦\nlvertneqq ≨︀\nlvnE ≨︀\nmDDot ∺\nmacr ¯\nmale ♂\nmalt ✠\nmaltese ✠\nmap ↦\nmapsto ↦\nmapstodown ↧\nmapstoleft ↤\nmapstoup ↥\nmarker ▮\nmcomma ⨩\nmcy м\nmdash —\nmeasuredangle ∡\
\nmfr 𝔪\nmho ℧\nmicro µ\nmid ∣\nmidast *\nmidcir ⫰\nmiddot ·\nminus −\nminusb ⊟\nminusd ∸\nminusdu ⨪\nmlcp ⫛\nmldr …\nmnplus ∓\nmodels ⊧\nmopf 𝕞\nmp ∓\nmscr 𝓂\nmstpos ∾\nmu μ\nmultimap ⊸\nmumap ⊸\
\nnGg ⋙̸\nnGt ≫⃒\nnGtv ≫̸\nnLeftarrow ⇍\nnLeftrightarrow ⇎\nnLl ⋘̸\nnLt ≪⃒\nnLtv ≪̸\nnRightarrow ⇏\nnVDash ⊯\nnVdash ⊮\nnabla ∇\nnacute ń\nnang ∠⃒\nnap ≉\nnapE ⩰̸\nnapid ≋̸\nnapos ŉ\nnapprox ≉\
\nnatur ♮\nnatural ♮\nnaturals ℕ\nnbsp \u{a0}\nnbump ≎̸\nnbumpe ≏̸\nncap ⩃\nncaron ň\nncedil ņ\nncong ≇\nncongdot ⩭̸\nncup ⩂\nncy н\nndash –\nne ≠\nneArr ⇗\nnearhk ⤤\nnearr ↗\nnearrow ↗\nnedot ≐̸\
\nnequiv ≢\nnesear ⤨\nnesim ≂̸\nnexist ∄\nnexists ∄\nnfr 𝔫\nngE ≧̸\nnge ≱\nngeq ≱\nngeqq ≧̸\nngeqslant ⩾̸\nnges ⩾̸\nngsim ≵\nngt ≯\nngtr ≯\nnhArr ⇎\nnharr ↮\nnhpar ⫲\nni ∋\nnis ⋼\nnisd ⋺\nniv ∋\
\nnjcy њ\nnlArr ⇍\nnlE ≦̸\nnlarr ↚\nnldr ‥\nnle ≰\nnleftarrow ↚\nnleftrightarrow ↮\nnleq ≰\nnleqq ≦̸\nnleqslant ⩽̸\nnles ⩽̸\nnless ≮\nnlsim ≴\nnlt ≮\nnltri ⋪\nnltrie ⋬\nnmid ∤\nnopf 𝕟\nnot ¬\nnotin ∉\
\nnotinE ⋹̸\nnotindot ⋵̸\nnotinva ∉\nnotinvb ⋷\nnotinvc ⋶\nnotni ∌\nnotniva ∌\nnotnivb ⋾\nnotnivc ⋽\nnpar ∦\nnparallel ∦\nnparsl ⫽⃥\nnpart ∂̸\nnpolint ⨔\nnpr ⊀\nnprcue ⋠\nnpre ⪯̸\nnprec ⊀\nnpreceq ⪯̸\
\nnrArr ⇏\nnrarr ↛\nnrarrc ⤳̸\nnrarrw ↝̸\nnrightarrow ↛\nnrtri ⋫\nnrtrie ⋭\nnsc ⊁\nnsccue ⋡\nnsce ⪰̸\nnscr 𝓃\nnshortmid ∤\nnshortparallel ∦\nnsim ≁\nnsime ≄\nnsimeq ≄\nnsmid ∤\nnspar ∦\nnsqsube ⋢\
\nnsqsupe ⋣\nnsub ⊄\nnsubE ⫅̸\nnsube ⊈\nnsubset ⊂⃒\nnsubseteq ⊈\nnsubseteqq ⫅̸\nnsucc ⊁\nnsucceq ⪰̸\nnsup ⊅\nnsupE ⫆̸\nnsupe ⊉\nnsupset ⊃⃒\nnsupseteq ⊉\nnsupseteqq ⫆̸\nntgl ≹\nntilde ñ\nntlg ≸\
\nntriangleleft ⋪\nntrianglelefteq ⋬\nntriangleright ⋫\nntrianglerighteq ⋭\nnu ν\nnum #\nnumero №\nnumsp \u{2007}\nnvDash ⊭\nnvHarr ⤄\nnvap ≍⃒\nnvdash ⊬\nnvge ≥⃒\nnvgt >⃒\nnvinfin ⧞\nnvlArr ⤂\nnvle ≤⃒\
\nnvlt <⃒\nnvltrie ⊴⃒\nnvrArr ⤃\nnvrtrie ⊵⃒\nnvsim ∼⃒\nnwArr ⇖\nnwarhk ⤣\nnwarr ↖\nnwarrow ↖\nnwnear ⤧\noS Ⓢ\noacute ó\noast ⊛\nocir ⊚\nocirc ô\nocy о\nodash ⊝\nodblac ő\nodiv ⨸\nodot ⊙\nodsold ⦼\
\noelig œ\nofcir ⦿\nofr 𝔬\nogon ˛\nograve ò\nogt ⧁\nohbar ⦵\nohm Ω\noint ∮\nolarr ↺\nolcir ⦾\nolcross ⦻\noline ‾\nolt ⧀\nomacr ō\nomega ω\nomicron ο\nomid ⦶\nominus ⊖\noopf 𝕠\nopar ⦷\noperp ⦹\noplus ⊕\
\nor ∨\norarr ↻\nord ⩝\norder ℴ\norderof ℴ\nordf ª\nordm º\norigof ⊶\noror ⩖\norslope ⩗\norv ⩛\noscr ℴ\noslash ø\nosol ⊘\notilde õ\notimes ⊗\notimesas ⨶\nouml ö\novbar ⌽\npar ∥\npara ¶\nparallel ∥\
\nparsim ⫳\nparsl ⫽\npart ∂\npcy п\npercnt %\nperiod .\npermil ‰\nperp ⊥\npertenk ‱\npfr 𝔭\nphi φ\nphiv ϕ\nphmmat ℳ\nphone ☎\npi π\npitchfork ⋔\npiv ϖ\nplanck ℏ\nplanckh ℎ\nplankv ℏ\nplus +\
\nplusacir ⨣\nplusb ⊞\npluscir ⨢\nplusdo ∔\nplusdu ⨥\npluse ⩲\nplusmn ±\nplussim ⨦\nplustwo ⨧\npm ±\npointint ⨕\npopf 𝕡\npound £\npr ≺\nprE ⪳\nprap ⪷\nprcue ≼\npre ⪯\nprec ≺\nprecapprox ⪷\
\npreccurlyeq ≼\npreceq ⪯\nprecnapprox ⪹\nprecneqq ⪵\nprecnsim ⋨\nprecsim ≾\nprime ′\nprimes ℙ\nprnE ⪵\nprnap ⪹\nprnsim ⋨\nprod ∏\nprofalar ⌮\nprofline ⌒\nprofsurf ⌓\nprop ∝\npropto ∝\nprsim ≾\
\nprurel ⊰\npscr 𝓅\npsi ψ\npuncsp \u{2008}\nqfr 𝔮\nqint ⨌\nqopf 𝕢\nqprime ⁗\nqscr 𝓆\nquaternions ℍ\nquatint ⨖\nquest ?\nquesteq ≟\nquot \u{22}\nrAarr ⇛\nrArr ⇒\nrAtail ⤜\nrBarr ⤏\nrHar ⥤\nrace ∽̱\
\nracute ŕ\nradic √\nraemptyv ⦳\nrang ⟩\nrangd ⦒\nrange ⦥\nrangle ⟩\nraquo »\nrarr →\nrarrap ⥵\nrarrb ⇥\nrarrbfs ⤠\nrarrc ⤳\nrarrfs ⤞\nrarrhk ↪\nrarrlp ↬\nrarrpl ⥅\nrarrsim ⥴\nrarrtl ↣\nrarrw ↝\
\nratail ⤚\nratio ∶\nrationals ℚ\nrbarr ⤍\nrbbrk ❳\nrbrace }\nrbrack ]\nrbrke ⦌\nrbrksld ⦎\nrbrkslu ⦐\nrcaron ř\nrcedil ŗ\nrceil ⌉\nrcub }\nrcy р\nrdca ⤷\nrdldhar ⥩\nrdquo ”\nrdquor ”\nrdsh ↳\nreal ℜ\
\nrealine ℛ\nrealpart ℜ\nreals ℝ\nrect ▭\nreg ®\nrfisht ⥽\nrfloor ⌋\nrfr 𝔯\nrhard ⇁\nrharu ⇀\nrharul ⥬\nrho ρ\nrhov ϱ\nrightarrow →\nrightarrowtail ↣\nrightharpoondown ⇁\nrightharpoonup ⇀\
\nrightleftarrows ⇄\nrightleftharpoons ⇌\nrightrightarrows ⇉\nrightsquigarrow ↝\nrightthreetimes ⋌\nring ˚\nrisingdotseq ≓\nrlarr ⇄\nrlhar ⇌\nrlm \u{200f}\nrmoust ⎱\nrmoustache ⎱\nrnmid ⫮\nroang ⟭\
\nroarr ⇾\nrobrk ⟧\nropar ⦆\nropf 𝕣\nroplus ⨮\nrotimes ⨵\nrpar )\nrpargt ⦔\nrppolint ⨒\nrrarr ⇉\nrsaquo ›\nrscr 𝓇\nrsh ↱\nrsqb ]\nrsquo ’\nrsquor ’\nrthree ⋌\nrtimes ⋊\nrtri ▹\nrtrie ⊵\nrtrif ▸\
\nrtriltri ⧎\nruluhar ⥨\nrx ℞\nsacute ś\nsbquo ‚\nsc ≻\nscE ⪴\nscap ⪸\nscaron š\nsccue ≽\nsce ⪰\nscedil ş\nscirc ŝ\nscnE ⪶\nscnap ⪺\nscnsim ⋩\nscpolint ⨓\nscsim ≿\nscy с\nsdot ⋅\nsdotb ⊡\nsdote ⩦\
\nseArr ⇘\nsearhk ⤥\nsearr ↘\nsearrow ↘\nsect §\nsemi ;\nseswar ⤩\nsetminus ∖\nsetmn ∖\nsext ✶\nsfr 𝔰\nsfrown ⌢\nsharp ♯\nshchcy щ\nshcy ш\nshortmid ∣\nshortparallel ∥\nshy \u{ad}\nsigma σ\nsigmaf ς\
\nsigmav ς\nsim ∼\nsimdot ⩪\nsime ≃\nsimeq ≃\nsimg ⪞\nsimgE ⪠\nsiml ⪝\nsimlE ⪟\nsimne ≆\nsimplus ⨤\nsimrarr ⥲\nslarr ←\nsmallsetminus ∖\nsmashp ⨳\nsmeparsl ⧤\nsmid ∣\nsmile ⌣\nsmt ⪪\nsmte ⪬\nsmtes ⪬︀\
\nsoftcy ь\nsol /\nsolb ⧄\nsolbar ⌿\nsopf 𝕤\nspades ♠\nspadesuit ♠\nspar ∥\nsqcap ⊓\nsqcaps ⊓︀\nsqcup ⊔\nsqcups ⊔︀\nsqsub ⊏\nsqsube ⊑\nsqsubset ⊏\nsqsubseteq ⊑\nsqsup ⊐\nsqsupe ⊒\nsqsupset ⊐\
\nsqsupseteq ⊒\nsqu □\nsquare □\nsquarf ▪\nsquf ▪\nsrarr →\nsscr 𝓈\nssetmn ∖\nssmile ⌣\nsstarf ⋆\nstar ☆\nstarf ★\nstraightepsilon ϵ\nstraightphi ϕ\nstrns ¯\nsub ⊂\nsubE ⫅\nsubdot ⪽\nsube ⊆\nsubedot ⫃\
\nsubmult ⫁\nsubnE ⫋\nsubne ⊊\nsubplus ⪿\nsubrarr ⥹\nsubset ⊂\nsubseteq ⊆\nsubseteqq ⫅\nsubsetneq ⊊\nsubsetneqq ⫋\nsubsim ⫇\nsubsub ⫕\nsubsup ⫓\nsucc ≻\nsuccapprox ⪸\nsucccurlyeq ≽\nsucceq ⪰\
\nsuccnapprox ⪺\nsuccneqq ⪶\nsuccnsim ⋩\nsuccsim ≿\nsum ∑\nsung ♪\nsup ⊃\nsup1 ¹\nsup2 ²\nsup3 ³\nsupE ⫆\nsupdot ⪾\nsupdsub ⫘\nsupe ⊇\nsupedot ⫄\nsuphsol ⟉\nsuphsub ⫗\nsuplarr ⥻\nsupmult ⫂\nsupnE ⫌\
\nsupne ⊋\nsupplus ⫀\nsupset ⊃\nsupseteq ⊇\nsupseteqq ⫆\nsupsetneq ⊋\nsupsetneqq ⫌\nsupsim ⫈\nsupsub ⫔\nsupsup ⫖\nswArr ⇙\nswarhk ⤦\nswarr ↙\nswarrow ↙\nswnwar ⤪\nszlig ß\ntarget ⌖\ntau τ\ntbrk ⎴\
\ntcaron ť\ntcedil ţ\ntcy т\ntdot ⃛\ntelrec ⌕\ntfr 𝔱\nthere4 ∴\ntherefore ∴\ntheta θ\nthetasym ϑ\nthetav ϑ\nthickapprox ≈\nthicksim ∼\nthinsp \u{2009}\nthkap ≈\nthksim ∼\nthorn þ\ntilde ˜\ntimes ×\
\ntimesb ⊠\ntimesbar ⨱\ntimesd ⨰\ntint ∭\ntoea ⤨\ntop ⊤\ntopbot ⌶\ntopcir ⫱\ntopf 𝕥\ntopfork ⫚\ntosa ⤩\ntprime ‴\ntrade ™\ntriangle ▵\ntriangledown ▿\ntriangleleft ◃\ntrianglelefteq ⊴\ntriangleq ≜\
\ntriangleright ▹\ntrianglerighteq ⊵\ntridot ◬\ntrie ≜\ntriminus ⨺\ntriplus ⨹\ntrisb ⧍\ntritime ⨻\ntrpezium ⏢\ntscr 𝓉\ntscy ц\ntshcy ћ\ntstrok ŧ\ntwixt ≬\ntwoheadleftarrow ↞\ntwoheadrightarrow ↠\
\nuArr ⇑\nuHar ⥣\nuacute ú\nuarr ↑\nubrcy ў\nubreve ŭ\nucirc û\nucy у\nudarr ⇅\nudblac ű\nudhar ⥮\nufisht ⥾\nufr 𝔲\nugrave ù\nuharl ↿\nuharr ↾\nuhblk ▀\nulcorn ⌜\nulcorner ⌜\nulcrop ⌏\nultri ◸\
\numacr ū\numl ¨\nuogon ų\nuopf 𝕦\nuparrow ↑\nupdownarrow ↕\nupharpoonleft ↿\nupharpoonright ↾\nuplus ⊎\nupsi υ\nupsih ϒ\nupsilon υ\nupuparrows ⇈\nurcorn ⌝\nurcorner ⌝\nurcrop ⌎\nuring ů\nurtri ◹\
\nuscr 𝓊\nutdot ⋰\nutilde ũ\nutri ▵\nutrif ▴\nuuarr ⇈\nuuml ü\nuwangle ⦧\nvArr ⇕\nvBar ⫨\nvBarv ⫩\nvDash ⊨\nvangrt ⦜\nvarepsilon ϵ\nvarkappa ϰ\nvarnothing ∅\nvarphi ϕ\nvarpi ϖ\nvarpropto ∝\nvarr ↕\
\nvarrho ϱ\nvarsigma ς\nvarsubsetneq ⊊︀\nvarsubsetneqq ⫋︀\nvarsupsetneq ⊋︀\nvarsupsetneqq ⫌︀\nvartheta ϑ\nvartriangleleft ⊲\nvartriangleright ⊳\nvcy в\nvdash ⊢\nvee ∨\nveebar ⊻\nveeeq ≚\nvellip ⋮\
\nverbar |\nvert |\nvfr 𝔳\nvltri ⊲\nvnsub ⊂⃒\nvnsup ⊃⃒\nvopf 𝕧\nvprop ∝\nvrtri ⊳\nvscr 𝓋\nvsubnE ⫋︀\nvsubne ⊊︀\nvsupnE ⫌︀\nvsupne ⊋︀\nvzigzag ⦚\nwcirc ŵ\nwedbar ⩟\nwedge ∧\nwedgeq ≙\nweierp ℘\nwfr 𝔴\
\nwopf 𝕨\nwp ℘\nwr ≀\nwreath ≀\nwscr 𝓌\nxcap ⋂\nxcirc ◯\nxcup ⋃\nxdtri ▽\nxfr 𝔵\nxhArr ⟺\nxharr ⟷\nxi ξ\nxlArr ⟸\nxlarr ⟵\nxmap ⟼\nxnis ⋻\nxodot ⨀\nxopf 𝕩\nxoplus ⨁\nxotime ⨂\nxrArr ⟹\nxrarr ⟶\nxscr 𝓍\
\nxsqcup ⨆\nxuplus ⨄\nxutri △\nxvee ⋁\nxwedge ⋀\nyacute ý\nyacy я\nycirc ŷ\nycy ы\nyen ¥\nyfr 𝔶\nyicy ї\nyopf 𝕪\nyscr 𝓎\nyucy ю\nyuml ÿ\nzacute ź\nzcaron ž\nzcy з\nzdot ż\nzeetrf ℨ\nzeta ζ\nzfr 𝔷\
\nzhcy ж\nzigrarr ⇝\nzopf 𝕫\nzscr 𝓏\nzwj \u{200d}\nzwnj \u{200c}\n";
