--
-- PostgreSQL database dump
--

\restrict FICTICIO

-- Dumped from database version 16.16 (Ubuntu 16.16-0ubuntu0.24.04.1)
-- Dumped by pg_dump version 17.10 (Ubuntu 17.10-0ubuntu0.25.10.1)

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: lab; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA lab;


ALTER SCHEMA lab OWNER TO postgres;

--
-- Name: answer(); Type: FUNCTION; Schema: lab; Owner: postgres
--

CREATE FUNCTION lab.answer() RETURNS integer
    LANGUAGE plpgsql
    AS $$ BEGIN RETURN 42; END; $$;


ALTER FUNCTION lab.answer() OWNER TO postgres;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: Copies; Type: TABLE; Schema: lab; Owner: postgres
--

CREATE TABLE lab."Copies" (
    id integer,
    title_id integer,
    "Barcode" text
);
ALTER TABLE ONLY lab."Copies" ALTER COLUMN id SET (pg_attver=26485192);
ALTER TABLE ONLY lab."Copies" ALTER COLUMN title_id SET (pg_attver=26485192);
ALTER TABLE ONLY lab."Copies" ALTER COLUMN "Barcode" SET (pg_attver=26485192);


ALTER TABLE lab."Copies" OWNER TO postgres;

--
-- Name: empty_table; Type: TABLE; Schema: lab; Owner: postgres
--

CREATE TABLE lab.empty_table (
    id integer,
    value text
);
ALTER TABLE ONLY lab.empty_table ALTER COLUMN id SET (pg_attver=26504952);
ALTER TABLE ONLY lab.empty_table ALTER COLUMN value SET (pg_attver=26504952);


ALTER TABLE lab.empty_table OWNER TO postgres;

--
-- Name: titles; Type: TABLE; Schema: lab; Owner: postgres
--

CREATE TABLE lab.titles (
    id integer NOT NULL,
    title text,
    note text
);
ALTER TABLE ONLY lab.titles ALTER COLUMN id SET (pg_attver=26470800);
ALTER TABLE ONLY lab.titles ALTER COLUMN title SET (pg_attver=26470800);
ALTER TABLE ONLY lab.titles ALTER COLUMN note SET (pg_attver=26470800);


ALTER TABLE lab.titles OWNER TO postgres;

--
-- Name: shown; Type: VIEW; Schema: lab; Owner: postgres
--

CREATE VIEW lab.shown AS
 SELECT title
   FROM lab.titles;


ALTER VIEW lab.shown OWNER TO postgres;

--
-- Name: files; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.files (
    id integer,
    content oid
);
ALTER TABLE ONLY public.files ALTER COLUMN id SET (pg_attver=26516760);
ALTER TABLE ONLY public.files ALTER COLUMN content SET (pg_attver=26516760);


ALTER TABLE public.files OWNER TO postgres;

--
-- Data for Name: Copies; Type: TABLE DATA; Schema: lab; Owner: postgres
--

COPY lab."Copies" (id, title_id, "Barcode") FROM stdin;
1	2	T000001
2	3	T000002
3	4	T000003
4	5	T000004
5	6	T000005
6	7	T000006
7	8	T000007
8	9	T000008
9	10	T000009
10	11	T000010
11	12	T000011
12	13	T000012
13	14	T000013
14	15	T000014
15	16	T000015
16	17	T000016
17	18	T000017
18	19	T000018
19	20	T000019
20	21	T000020
21	22	T000021
22	23	T000022
23	24	T000023
24	25	T000024
25	26	T000025
26	27	T000026
27	28	T000027
28	29	T000028
29	30	T000029
30	31	T000030
31	32	T000031
32	33	T000032
33	34	T000033
34	35	T000034
35	36	T000035
36	37	T000036
37	38	T000037
38	39	T000038
39	40	T000039
40	41	T000040
41	42	T000041
42	43	T000042
43	44	T000043
44	45	T000044
45	46	T000045
46	47	T000046
47	48	T000047
48	49	T000048
49	50	T000049
50	51	T000050
51	52	T000051
52	53	T000052
53	54	T000053
54	55	T000054
55	56	T000055
56	57	T000056
57	58	T000057
58	59	T000058
59	60	T000059
60	61	T000060
61	62	T000061
62	63	T000062
63	64	T000063
64	65	T000064
65	66	T000065
66	67	T000066
67	68	T000067
68	69	T000068
69	70	T000069
70	71	T000070
71	72	T000071
72	73	T000072
73	74	T000073
74	75	T000074
75	76	T000075
76	77	T000076
77	78	T000077
78	79	T000078
79	80	T000079
80	81	T000080
81	82	T000081
82	83	T000082
83	84	T000083
84	85	T000084
85	86	T000085
86	87	T000086
87	88	T000087
88	89	T000088
89	90	T000089
90	91	T000090
91	92	T000091
92	93	T000092
93	94	T000093
94	95	T000094
95	96	T000095
96	97	T000096
97	98	T000097
98	99	T000098
99	100	T000099
100	101	T000100
101	102	T000101
102	103	T000102
103	104	T000103
104	105	T000104
105	106	T000105
106	107	T000106
107	108	T000107
108	109	T000108
109	110	T000109
110	111	T000110
111	112	T000111
112	113	T000112
113	114	T000113
114	115	T000114
115	116	T000115
116	117	T000116
117	118	T000117
118	119	T000118
119	120	T000119
120	121	T000120
121	122	T000121
122	123	T000122
123	124	T000123
124	125	T000124
125	126	T000125
126	127	T000126
127	128	T000127
128	129	T000128
129	130	T000129
130	131	T000130
131	132	T000131
132	133	T000132
133	134	T000133
134	135	T000134
135	136	T000135
136	137	T000136
137	138	T000137
138	139	T000138
139	140	T000139
140	141	T000140
141	142	T000141
142	143	T000142
143	144	T000143
144	145	T000144
145	146	T000145
146	147	T000146
147	148	T000147
148	149	T000148
149	150	T000149
150	151	T000150
151	152	T000151
152	153	T000152
153	154	T000153
154	155	T000154
155	156	T000155
156	157	T000156
157	158	T000157
158	159	T000158
159	160	T000159
160	161	T000160
161	162	T000161
162	163	T000162
163	164	T000163
164	165	T000164
165	166	T000165
166	167	T000166
167	168	T000167
168	169	T000168
169	170	T000169
170	171	T000170
171	172	T000171
172	173	T000172
173	174	T000173
174	175	T000174
175	176	T000175
176	177	T000176
177	178	T000177
178	179	T000178
179	180	T000179
180	181	T000180
181	182	T000181
182	183	T000182
183	184	T000183
184	185	T000184
185	186	T000185
186	187	T000186
187	188	T000187
188	189	T000188
189	190	T000189
190	191	T000190
191	192	T000191
192	193	T000192
193	194	T000193
194	195	T000194
195	196	T000195
196	197	T000196
197	198	T000197
198	199	T000198
199	200	T000199
200	201	T000200
201	202	T000201
202	203	T000202
203	204	T000203
204	205	T000204
205	206	T000205
206	207	T000206
207	208	T000207
208	209	T000208
209	210	T000209
210	211	T000210
211	212	T000211
212	213	T000212
213	214	T000213
214	215	T000214
215	216	T000215
216	217	T000216
217	218	T000217
218	219	T000218
219	220	T000219
220	221	T000220
221	222	T000221
222	223	T000222
223	224	T000223
224	225	T000224
225	226	T000225
226	227	T000226
227	228	T000227
228	229	T000228
229	230	T000229
230	231	T000230
231	232	T000231
232	233	T000232
233	234	T000233
234	235	T000234
235	236	T000235
236	237	T000236
237	238	T000237
238	239	T000238
239	240	T000239
240	241	T000240
241	242	T000241
242	243	T000242
243	244	T000243
244	245	T000244
245	246	T000245
246	247	T000246
247	248	T000247
248	249	T000248
249	250	T000249
250	251	T000250
251	252	T000251
252	253	T000252
253	254	T000253
254	255	T000254
255	256	T000255
256	257	T000256
257	258	T000257
258	259	T000258
259	260	T000259
260	261	T000260
261	262	T000261
262	263	T000262
263	264	T000263
264	265	T000264
265	266	T000265
266	267	T000266
267	268	T000267
268	269	T000268
269	270	T000269
270	271	T000270
271	272	T000271
272	273	T000272
273	274	T000273
274	275	T000274
275	276	T000275
276	277	T000276
277	278	T000277
278	279	T000278
279	280	T000279
280	281	T000280
281	282	T000281
282	283	T000282
283	284	T000283
284	285	T000284
285	286	T000285
286	287	T000286
287	288	T000287
288	289	T000288
289	290	T000289
290	291	T000290
291	292	T000291
292	293	T000292
293	294	T000293
294	295	T000294
295	296	T000295
296	297	T000296
297	298	T000297
298	299	T000298
299	300	T000299
300	301	T000300
\.


--
-- Data for Name: empty_table; Type: TABLE DATA; Schema: lab; Owner: postgres
--

COPY lab.empty_table (id, value) FROM stdin;
\.


--
-- Data for Name: titles; Type: TABLE DATA; Schema: lab; Owner: postgres
--

COPY lab.titles (id, title, note) FROM stdin;
1	Dom Casmurro	\N
2	Vidas secas	
3	Line\nbreak\tand tab	back\\slash \\N \\.
4	Ação, coração e pão	\\.
5	COPY lab.titles (id) FROM stdin;	-- not a comment
6	Título fictício 6	texto texto texto texto texto texto 
7	Título fictício 7	
8	Título fictício 8	texto 
9	Título fictício 9	texto texto 
10	Título fictício 10	texto texto texto 
11	Título fictício 11	texto texto texto texto 
12	Título fictício 12	texto texto texto texto texto 
13	Título fictício 13	texto texto texto texto texto texto 
14	Título fictício 14	
15	Título fictício 15	texto 
16	Título fictício 16	texto texto 
17	Título fictício 17	texto texto texto 
18	Título fictício 18	texto texto texto texto 
19	Título fictício 19	texto texto texto texto texto 
20	Título fictício 20	texto texto texto texto texto texto 
21	Título fictício 21	
22	Título fictício 22	texto 
23	Título fictício 23	texto texto 
24	Título fictício 24	texto texto texto 
25	Título fictício 25	texto texto texto texto 
26	Título fictício 26	texto texto texto texto texto 
27	Título fictício 27	texto texto texto texto texto texto 
28	Título fictício 28	
29	Título fictício 29	texto 
30	Título fictício 30	texto texto 
31	Título fictício 31	texto texto texto 
32	Título fictício 32	texto texto texto texto 
33	Título fictício 33	texto texto texto texto texto 
34	Título fictício 34	texto texto texto texto texto texto 
35	Título fictício 35	
36	Título fictício 36	texto 
37	Título fictício 37	texto texto 
38	Título fictício 38	texto texto texto 
39	Título fictício 39	texto texto texto texto 
40	Título fictício 40	texto texto texto texto texto 
41	Título fictício 41	texto texto texto texto texto texto 
42	Título fictício 42	
43	Título fictício 43	texto 
44	Título fictício 44	texto texto 
45	Título fictício 45	texto texto texto 
46	Título fictício 46	texto texto texto texto 
47	Título fictício 47	texto texto texto texto texto 
48	Título fictício 48	texto texto texto texto texto texto 
49	Título fictício 49	
50	Título fictício 50	texto 
51	Título fictício 51	texto texto 
52	Título fictício 52	texto texto texto 
53	Título fictício 53	texto texto texto texto 
54	Título fictício 54	texto texto texto texto texto 
55	Título fictício 55	texto texto texto texto texto texto 
56	Título fictício 56	
57	Título fictício 57	texto 
58	Título fictício 58	texto texto 
59	Título fictício 59	texto texto texto 
60	Título fictício 60	texto texto texto texto 
61	Título fictício 61	texto texto texto texto texto 
62	Título fictício 62	texto texto texto texto texto texto 
63	Título fictício 63	
64	Título fictício 64	texto 
65	Título fictício 65	texto texto 
66	Título fictício 66	texto texto texto 
67	Título fictício 67	texto texto texto texto 
68	Título fictício 68	texto texto texto texto texto 
69	Título fictício 69	texto texto texto texto texto texto 
70	Título fictício 70	
71	Título fictício 71	texto 
72	Título fictício 72	texto texto 
73	Título fictício 73	texto texto texto 
74	Título fictício 74	texto texto texto texto 
75	Título fictício 75	texto texto texto texto texto 
76	Título fictício 76	texto texto texto texto texto texto 
77	Título fictício 77	
78	Título fictício 78	texto 
79	Título fictício 79	texto texto 
80	Título fictício 80	texto texto texto 
81	Título fictício 81	texto texto texto texto 
82	Título fictício 82	texto texto texto texto texto 
83	Título fictício 83	texto texto texto texto texto texto 
84	Título fictício 84	
85	Título fictício 85	texto 
86	Título fictício 86	texto texto 
87	Título fictício 87	texto texto texto 
88	Título fictício 88	texto texto texto texto 
89	Título fictício 89	texto texto texto texto texto 
90	Título fictício 90	texto texto texto texto texto texto 
91	Título fictício 91	
92	Título fictício 92	texto 
93	Título fictício 93	texto texto 
94	Título fictício 94	texto texto texto 
95	Título fictício 95	texto texto texto texto 
96	Título fictício 96	texto texto texto texto texto 
97	Título fictício 97	texto texto texto texto texto texto 
98	Título fictício 98	
99	Título fictício 99	texto 
100	Título fictício 100	texto texto 
101	Título fictício 101	texto texto texto 
102	Título fictício 102	texto texto texto texto 
103	Título fictício 103	texto texto texto texto texto 
104	Título fictício 104	texto texto texto texto texto texto 
105	Título fictício 105	
106	Título fictício 106	texto 
107	Título fictício 107	texto texto 
108	Título fictício 108	texto texto texto 
109	Título fictício 109	texto texto texto texto 
110	Título fictício 110	texto texto texto texto texto 
111	Título fictício 111	texto texto texto texto texto texto 
112	Título fictício 112	
113	Título fictício 113	texto 
114	Título fictício 114	texto texto 
115	Título fictício 115	texto texto texto 
116	Título fictício 116	texto texto texto texto 
117	Título fictício 117	texto texto texto texto texto 
118	Título fictício 118	texto texto texto texto texto texto 
119	Título fictício 119	
120	Título fictício 120	texto 
121	Título fictício 121	texto texto 
122	Título fictício 122	texto texto texto 
123	Título fictício 123	texto texto texto texto 
124	Título fictício 124	texto texto texto texto texto 
125	Título fictício 125	texto texto texto texto texto texto 
126	Título fictício 126	
127	Título fictício 127	texto 
128	Título fictício 128	texto texto 
129	Título fictício 129	texto texto texto 
130	Título fictício 130	texto texto texto texto 
131	Título fictício 131	texto texto texto texto texto 
132	Título fictício 132	texto texto texto texto texto texto 
133	Título fictício 133	
134	Título fictício 134	texto 
135	Título fictício 135	texto texto 
136	Título fictício 136	texto texto texto 
137	Título fictício 137	texto texto texto texto 
138	Título fictício 138	texto texto texto texto texto 
139	Título fictício 139	texto texto texto texto texto texto 
140	Título fictício 140	
141	Título fictício 141	texto 
142	Título fictício 142	texto texto 
143	Título fictício 143	texto texto texto 
144	Título fictício 144	texto texto texto texto 
145	Título fictício 145	texto texto texto texto texto 
146	Título fictício 146	texto texto texto texto texto texto 
147	Título fictício 147	
148	Título fictício 148	texto 
149	Título fictício 149	texto texto 
150	Título fictício 150	texto texto texto 
151	Título fictício 151	texto texto texto texto 
152	Título fictício 152	texto texto texto texto texto 
153	Título fictício 153	texto texto texto texto texto texto 
154	Título fictício 154	
155	Título fictício 155	texto 
156	Título fictício 156	texto texto 
157	Título fictício 157	texto texto texto 
158	Título fictício 158	texto texto texto texto 
159	Título fictício 159	texto texto texto texto texto 
160	Título fictício 160	texto texto texto texto texto texto 
161	Título fictício 161	
162	Título fictício 162	texto 
163	Título fictício 163	texto texto 
164	Título fictício 164	texto texto texto 
165	Título fictício 165	texto texto texto texto 
166	Título fictício 166	texto texto texto texto texto 
167	Título fictício 167	texto texto texto texto texto texto 
168	Título fictício 168	
169	Título fictício 169	texto 
170	Título fictício 170	texto texto 
171	Título fictício 171	texto texto texto 
172	Título fictício 172	texto texto texto texto 
173	Título fictício 173	texto texto texto texto texto 
174	Título fictício 174	texto texto texto texto texto texto 
175	Título fictício 175	
176	Título fictício 176	texto 
177	Título fictício 177	texto texto 
178	Título fictício 178	texto texto texto 
179	Título fictício 179	texto texto texto texto 
180	Título fictício 180	texto texto texto texto texto 
181	Título fictício 181	texto texto texto texto texto texto 
182	Título fictício 182	
183	Título fictício 183	texto 
184	Título fictício 184	texto texto 
185	Título fictício 185	texto texto texto 
186	Título fictício 186	texto texto texto texto 
187	Título fictício 187	texto texto texto texto texto 
188	Título fictício 188	texto texto texto texto texto texto 
189	Título fictício 189	
190	Título fictício 190	texto 
191	Título fictício 191	texto texto 
192	Título fictício 192	texto texto texto 
193	Título fictício 193	texto texto texto texto 
194	Título fictício 194	texto texto texto texto texto 
195	Título fictício 195	texto texto texto texto texto texto 
196	Título fictício 196	
197	Título fictício 197	texto 
198	Título fictício 198	texto texto 
199	Título fictício 199	texto texto texto 
200	Título fictício 200	texto texto texto texto 
201	Título fictício 201	texto texto texto texto texto 
202	Título fictício 202	texto texto texto texto texto texto 
203	Título fictício 203	
204	Título fictício 204	texto 
205	Título fictício 205	texto texto 
206	Título fictício 206	texto texto texto 
207	Título fictício 207	texto texto texto texto 
208	Título fictício 208	texto texto texto texto texto 
209	Título fictício 209	texto texto texto texto texto texto 
210	Título fictício 210	
211	Título fictício 211	texto 
212	Título fictício 212	texto texto 
213	Título fictício 213	texto texto texto 
214	Título fictício 214	texto texto texto texto 
215	Título fictício 215	texto texto texto texto texto 
216	Título fictício 216	texto texto texto texto texto texto 
217	Título fictício 217	
218	Título fictício 218	texto 
219	Título fictício 219	texto texto 
220	Título fictício 220	texto texto texto 
221	Título fictício 221	texto texto texto texto 
222	Título fictício 222	texto texto texto texto texto 
223	Título fictício 223	texto texto texto texto texto texto 
224	Título fictício 224	
225	Título fictício 225	texto 
226	Título fictício 226	texto texto 
227	Título fictício 227	texto texto texto 
228	Título fictício 228	texto texto texto texto 
229	Título fictício 229	texto texto texto texto texto 
230	Título fictício 230	texto texto texto texto texto texto 
231	Título fictício 231	
232	Título fictício 232	texto 
233	Título fictício 233	texto texto 
234	Título fictício 234	texto texto texto 
235	Título fictício 235	texto texto texto texto 
236	Título fictício 236	texto texto texto texto texto 
237	Título fictício 237	texto texto texto texto texto texto 
238	Título fictício 238	
239	Título fictício 239	texto 
240	Título fictício 240	texto texto 
241	Título fictício 241	texto texto texto 
242	Título fictício 242	texto texto texto texto 
243	Título fictício 243	texto texto texto texto texto 
244	Título fictício 244	texto texto texto texto texto texto 
245	Título fictício 245	
246	Título fictício 246	texto 
247	Título fictício 247	texto texto 
248	Título fictício 248	texto texto texto 
249	Título fictício 249	texto texto texto texto 
250	Título fictício 250	texto texto texto texto texto 
251	Título fictício 251	texto texto texto texto texto texto 
252	Título fictício 252	
253	Título fictício 253	texto 
254	Título fictício 254	texto texto 
255	Título fictício 255	texto texto texto 
256	Título fictício 256	texto texto texto texto 
257	Título fictício 257	texto texto texto texto texto 
258	Título fictício 258	texto texto texto texto texto texto 
259	Título fictício 259	
260	Título fictício 260	texto 
261	Título fictício 261	texto texto 
262	Título fictício 262	texto texto texto 
263	Título fictício 263	texto texto texto texto 
264	Título fictício 264	texto texto texto texto texto 
265	Título fictício 265	texto texto texto texto texto texto 
266	Título fictício 266	
267	Título fictício 267	texto 
268	Título fictício 268	texto texto 
269	Título fictício 269	texto texto texto 
270	Título fictício 270	texto texto texto texto 
271	Título fictício 271	texto texto texto texto texto 
272	Título fictício 272	texto texto texto texto texto texto 
273	Título fictício 273	
274	Título fictício 274	texto 
275	Título fictício 275	texto texto 
276	Título fictício 276	texto texto texto 
277	Título fictício 277	texto texto texto texto 
278	Título fictício 278	texto texto texto texto texto 
279	Título fictício 279	texto texto texto texto texto texto 
280	Título fictício 280	
281	Título fictício 281	texto 
282	Título fictício 282	texto texto 
283	Título fictício 283	texto texto texto 
284	Título fictício 284	texto texto texto texto 
285	Título fictício 285	texto texto texto texto texto 
286	Título fictício 286	texto texto texto texto texto texto 
287	Título fictício 287	
288	Título fictício 288	texto 
289	Título fictício 289	texto texto 
290	Título fictício 290	texto texto texto 
291	Título fictício 291	texto texto texto texto 
292	Título fictício 292	texto texto texto texto texto 
293	Título fictício 293	texto texto texto texto texto texto 
294	Título fictício 294	
295	Título fictício 295	texto 
296	Título fictício 296	texto texto 
297	Título fictício 297	texto texto texto 
298	Título fictício 298	texto texto texto texto 
299	Título fictício 299	texto texto texto texto texto 
300	Título fictício 300	texto texto texto texto texto texto 
301	Título fictício 301	
302	Título fictício 302	texto 
303	Título fictício 303	texto texto 
304	Título fictício 304	texto texto texto 
305	Título fictício 305	texto texto texto texto 
306	Título fictício 306	texto texto texto texto texto 
307	Título fictício 307	texto texto texto texto texto texto 
308	Título fictício 308	
309	Título fictício 309	texto 
310	Título fictício 310	texto texto 
311	Título fictício 311	texto texto texto 
312	Título fictício 312	texto texto texto texto 
313	Título fictício 313	texto texto texto texto texto 
314	Título fictício 314	texto texto texto texto texto texto 
315	Título fictício 315	
316	Título fictício 316	texto 
317	Título fictício 317	texto texto 
318	Título fictício 318	texto texto texto 
319	Título fictício 319	texto texto texto texto 
320	Título fictício 320	texto texto texto texto texto 
321	Título fictício 321	texto texto texto texto texto texto 
322	Título fictício 322	
323	Título fictício 323	texto 
324	Título fictício 324	texto texto 
325	Título fictício 325	texto texto texto 
326	Título fictício 326	texto texto texto texto 
327	Título fictício 327	texto texto texto texto texto 
328	Título fictício 328	texto texto texto texto texto texto 
329	Título fictício 329	
330	Título fictício 330	texto 
331	Título fictício 331	texto texto 
332	Título fictício 332	texto texto texto 
333	Título fictício 333	texto texto texto texto 
334	Título fictício 334	texto texto texto texto texto 
335	Título fictício 335	texto texto texto texto texto texto 
336	Título fictício 336	
337	Título fictício 337	texto 
338	Título fictício 338	texto texto 
339	Título fictício 339	texto texto texto 
340	Título fictício 340	texto texto texto texto 
341	Título fictício 341	texto texto texto texto texto 
342	Título fictício 342	texto texto texto texto texto texto 
343	Título fictício 343	
344	Título fictício 344	texto 
345	Título fictício 345	texto texto 
346	Título fictício 346	texto texto texto 
347	Título fictício 347	texto texto texto texto 
348	Título fictício 348	texto texto texto texto texto 
349	Título fictício 349	texto texto texto texto texto texto 
350	Título fictício 350	
351	Título fictício 351	texto 
352	Título fictício 352	texto texto 
353	Título fictício 353	texto texto texto 
354	Título fictício 354	texto texto texto texto 
355	Título fictício 355	texto texto texto texto texto 
356	Título fictício 356	texto texto texto texto texto texto 
357	Título fictício 357	
358	Título fictício 358	texto 
359	Título fictício 359	texto texto 
360	Título fictício 360	texto texto texto 
361	Título fictício 361	texto texto texto texto 
362	Título fictício 362	texto texto texto texto texto 
363	Título fictício 363	texto texto texto texto texto texto 
364	Título fictício 364	
365	Título fictício 365	texto 
366	Título fictício 366	texto texto 
367	Título fictício 367	texto texto texto 
368	Título fictício 368	texto texto texto texto 
369	Título fictício 369	texto texto texto texto texto 
370	Título fictício 370	texto texto texto texto texto texto 
371	Título fictício 371	
372	Título fictício 372	texto 
373	Título fictício 373	texto texto 
374	Título fictício 374	texto texto texto 
375	Título fictício 375	texto texto texto texto 
376	Título fictício 376	texto texto texto texto texto 
377	Título fictício 377	texto texto texto texto texto texto 
378	Título fictício 378	
379	Título fictício 379	texto 
380	Título fictício 380	texto texto 
381	Título fictício 381	texto texto texto 
382	Título fictício 382	texto texto texto texto 
383	Título fictício 383	texto texto texto texto texto 
384	Título fictício 384	texto texto texto texto texto texto 
385	Título fictício 385	
386	Título fictício 386	texto 
387	Título fictício 387	texto texto 
388	Título fictício 388	texto texto texto 
389	Título fictício 389	texto texto texto texto 
390	Título fictício 390	texto texto texto texto texto 
391	Título fictício 391	texto texto texto texto texto texto 
392	Título fictício 392	
393	Título fictício 393	texto 
394	Título fictício 394	texto texto 
395	Título fictício 395	texto texto texto 
396	Título fictício 396	texto texto texto texto 
397	Título fictício 397	texto texto texto texto texto 
398	Título fictício 398	texto texto texto texto texto texto 
399	Título fictício 399	
400	Título fictício 400	texto 
\.


--
-- Data for Name: files; Type: TABLE DATA; Schema: public; Owner: postgres
--

COPY public.files (id, content) FROM stdin;
1	16411
2	16412
3	16413
\.


--
-- Name: 16411..16413; Type: BLOB METADATA; Schema: -; Owner: postgres
--

SELECT pg_catalog.lo_create('16411');
SELECT pg_catalog.lo_create('16412');
SELECT pg_catalog.lo_create('16413');

ALTER LARGE OBJECT 16411 OWNER TO postgres;
ALTER LARGE OBJECT 16412 OWNER TO postgres;
ALTER LARGE OBJECT 16413 OWNER TO postgres;

--
-- Data for Name: 16411..16413; Type: BLOBS; Schema: -; Owner: postgres
--

BEGIN;

SELECT pg_catalog.lo_open('16411', 131072);
SELECT pg_catalog.lowrite(0, '\x66696374696f6e616c2066696c652031');
SELECT pg_catalog.lo_close(0);

SELECT pg_catalog.lo_open('16412', 131072);
SELECT pg_catalog.lowrite(0, '\x66696374696f6e616c2066696c652032');
SELECT pg_catalog.lo_close(0);

SELECT pg_catalog.lo_open('16413', 131072);
SELECT pg_catalog.lowrite(0, '\x66696374696f6e616c2066696c652033');
SELECT pg_catalog.lo_close(0);

COMMIT;

--
-- Name: titles titles_pkey; Type: CONSTRAINT; Schema: lab; Owner: postgres
--

ALTER TABLE ONLY lab.titles
    ADD CONSTRAINT titles_pkey PRIMARY KEY (id);


--
-- Name: Copies Copies_title_id_fkey; Type: FK CONSTRAINT; Schema: lab; Owner: postgres
--

ALTER TABLE ONLY lab."Copies"
    ADD CONSTRAINT "Copies_title_id_fkey" FOREIGN KEY (title_id) REFERENCES lab.titles(id);


--
-- PostgreSQL database dump complete
--

\unrestrict FICTICIO

